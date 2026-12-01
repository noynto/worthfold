//! L'épargne dans le patrimoine et les prévisions : des fonctions pures qui croisent les conditions d'un livret
//! (`savings`), ses valorisations saisies à la main (`valuation`) et les paiements prévus (`recurrence`).
//!
//! Un livret se valorise toujours à la main : la dernière valeur saisie est le **point de départ**. Quand on connaît ses
//! conditions, l'application estime ce qu'il devient ensuite (versements, intérêts versés le 31 décembre) : jusqu'à
//! la valeur saisie suivante, qui reprend la main.

use asset::Asset;
use chrono::{Days, NaiveDate};
use recurrence::{Amount, AmountStep, DayOfMonth, Direction, PlannedPayment, Schedule, Window};
use rust_decimal::Decimal;
use savings::{Anchor, Movement, MovementKind, Savings, Simulation};
use shared::{AssetId, Money, PlannedPaymentId};
use valuation::Valuation;

/// Combien de jours en avant on estime, pour les prévisions : le mois en cours et les douze suivants.
const HORIZON_DAYS: u64 = 400;

/// Les soldes saisis à la main pour un livret : une valorisation par date (la dernière saisie l'emporte), du plus
/// ancien au plus récent.
fn anchors(asset_id: &AssetId, valuations: &[Valuation]) -> Vec<Anchor> {
    let mut by_day: Vec<Anchor> = Vec::new();
    for valuation in valuations.iter().filter(|v| &v.asset_id == asset_id) {
        let anchor = Anchor {
            on: valuation.valued_on,
            balance: valuation.value.amount,
        };
        match by_day.iter_mut().find(|a| a.on == anchor.on) {
            Some(existing) => *existing = anchor,
            None => by_day.push(anchor),
        }
    }
    by_day.sort_by_key(|a| a.on);
    by_day
}

/// Les estimations d'un livret : une par valeur saisie, de sa date jusqu'à `until` ou jusqu'à la valeur saisie
/// suivante (qui l'emporte).
fn segments(
    savings: &Savings,
    valuations: &[Valuation],
    until: NaiveDate,
) -> Vec<(Anchor, Simulation)> {
    let anchors = anchors(&savings.asset_id, valuations);
    anchors
        .iter()
        .enumerate()
        .filter(|(_, a)| a.on <= until)
        .map(|(i, anchor)| {
            let end = anchors
                .get(i + 1)
                .and_then(|next| next.on.pred_opt())
                .map_or(until, |day| day.min(until));
            (*anchor, savings.simulate(*anchor, end))
        })
        .collect()
}

/// Les valorisations de tous les actifs, plus, pour chaque livret dont on connaît les conditions, celles que
/// l'estimation donne jusqu'à `until` : une valeur à chaque versement et à chaque versement d'intérêts.
/// Une valeur saisie à la main reste, et l'emporte à sa date.
pub fn with_estimated_valuations(
    assets: &[Asset],
    savings: &[Savings],
    valuations: &[Valuation],
    until: NaiveDate,
) -> Vec<Valuation> {
    let mut all = valuations.to_vec();
    for terms in savings {
        let Some(asset) = assets.iter().find(|a| a.id == terms.asset_id) else {
            continue;
        };
        for (anchor, simulation) in segments(terms, valuations, until) {
            all.extend(simulation.movements.iter().map(|movement| Valuation {
                id: shared::ValuationId::generate(),
                asset_id: terms.asset_id.clone(),
                value: Money::new(simulation.balance_on(anchor, movement.on), asset.currency),
                valued_on: movement.on,
            }));
        }
    }
    all
}

/// L'estimation d'un livret aujourd'hui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estimate {
    /// La valeur saisie qui sert de point de départ.
    pub anchor: Anchor,
    /// Le solde estimé aujourd'hui (versements et intérêts versés compris).
    pub balance: Decimal,
    /// Les intérêts déjà gagnés, qui seront versés le 31 décembre.
    pub accrued: Decimal,
    /// Le jour où le plafond est atteint, si les versements l'y mènent dans les 13 prochains mois.
    pub ceiling_reached_on: Option<NaiveDate>,
}

/// Le livret aujourd'hui, d'après sa dernière valeur saisie. `None` sans valeur saisie : rien d'où partir.
pub fn estimate(savings: &Savings, valuations: &[Valuation], today: NaiveDate) -> Option<Estimate> {
    let anchor = anchors(&savings.asset_id, valuations)
        .into_iter()
        .rfind(|a| a.on <= today)?;
    let simulation = savings.simulate(anchor, today);
    let ahead = savings.simulate(anchor, today + Days::new(HORIZON_DAYS));
    Some(Estimate {
        anchor,
        balance: simulation.balance_on(anchor, today),
        accrued: simulation.accrued,
        ceiling_reached_on: savings
            .ceiling
            .filter(|_| !savings.monthly_deposit.is_zero())
            .and_then(|_| first_skipped_deposit(savings, &ahead, anchor)),
    })
}

/// Le premier mois où le versement n'a pas pu se faire en entier : le plafond est atteint.
fn first_skipped_deposit(
    savings: &Savings,
    simulation: &Simulation,
    anchor: Anchor,
) -> Option<NaiveDate> {
    let deposits: Vec<&Movement> = simulation
        .movements
        .iter()
        .filter(|m| m.kind == MovementKind::Deposit)
        .collect();
    if let Some(partial) = deposits.iter().find(|m| m.amount < savings.monthly_deposit) {
        return Some(partial.on);
    }
    // Aucun versement incomplet : atteint seulement si le dernier laisse tout juste le livret au plafond.
    let ceiling = savings.ceiling?;
    deposits
        .last()
        .filter(|m| simulation.balance_on(anchor, m.on) >= ceiling)
        .map(|m| m.on)
}

/// Le paiement prévu que représente le versement régulier d'un livret : une sortie du compte d'où il part, chaque
/// mois, du montant du versement, jusqu'à ce que le plafond l'arrête. Il passe par les mêmes rouages que les autres
/// paiements : rapprochement avec les relevés, calendrier, prévisions.
pub fn planned_payments(
    assets: &[Asset],
    savings: &[Savings],
    valuations: &[Valuation],
    today: NaiveDate,
) -> Vec<PlannedPayment> {
    savings
        .iter()
        .filter_map(|terms| {
            let (account_id, pattern) = (terms.source_account_id.clone()?, terms.pattern.clone()?);
            if terms.monthly_deposit.is_zero() {
                return None;
            }
            let asset = assets.iter().find(|a| a.id == terms.asset_id)?;
            let money = |amount: Decimal| Money::new(amount, asset.currency);
            // D'après l'estimation à partir de la dernière valeur saisie quand il y en a une (le plafond arrête les
            // versements) ; sinon, un versement par mois sans limite.
            let deposits: Vec<Movement> = anchors(&terms.asset_id, valuations)
                .into_iter()
                .rfind(|a| a.on <= today)
                .map(|anchor| {
                    terms
                        .simulate(anchor, today + Days::new(HORIZON_DAYS))
                        .movements
                        .into_iter()
                        .filter(|m| m.kind == MovementKind::Deposit)
                        .collect()
                })
                .unwrap_or_default();
            let (steps, until) =
                if deposits.is_empty() && anchors(&terms.asset_id, valuations).is_empty() {
                    (
                        vec![AmountStep {
                            from: today,
                            value: money(terms.monthly_deposit),
                            margin: money(Decimal::ZERO),
                        }],
                        None,
                    )
                } else {
                    let mut steps: Vec<AmountStep> = Vec::new();
                    for deposit in &deposits {
                        if steps
                            .last()
                            .is_none_or(|s| s.value.amount != deposit.amount)
                        {
                            steps.push(AmountStep {
                                from: deposit.on,
                                value: money(deposit.amount),
                                margin: money(Decimal::ZERO),
                            });
                        }
                    }
                    let capped = deposits.last().is_some_and(|last| {
                        last.on + Days::new(45) < today + Days::new(HORIZON_DAYS)
                    });
                    (
                        steps,
                        capped.then(|| deposits.last().map(|m| m.on)).flatten(),
                    )
                };
            if steps.is_empty() {
                return None;
            }
            Some(PlannedPayment {
                id: PlannedPaymentId::from(format!("livret-{}", terms.asset_id)),
                label: format!("Versement {}", asset.name),
                pattern,
                direction: Direction::Out,
                account_id,
                category_id: None,
                schedule: Schedule::Monthly {
                    day: DayOfMonth::Day(terms.deposit_day),
                },
                amount: Amount {
                    steps,
                    revision: None,
                    observed: false,
                },
                window: Window {
                    from: None,
                    until,
                    occurrences: None,
                },
            })
        })
        .collect()
}

/// Les versements et les intérêts versés d'un livret après `today` (l'année qui vient et un peu plus), dans l'ordre.
pub fn movements_after(
    savings: &Savings,
    valuations: &[Valuation],
    today: NaiveDate,
) -> Vec<Movement> {
    let until = today + Days::new(HORIZON_DAYS);
    let mut movements: Vec<Movement> = segments(savings, valuations, until)
        .into_iter()
        .flat_map(|(_, simulation)| simulation.movements)
        .filter(|m| m.on > today)
        .collect();
    movements.sort_by_key(|m| m.on);
    movements
}

/// Ce que les livrets vont ajouter au patrimoine après `today`, par date : les versements (ils sortent d'un compte,
/// mais le livret grossit d'autant) et les intérêts versés. Ce n'est pas un appauvrissement du patrimoine projeté.
pub fn future_changes(
    savings: &[Savings],
    valuations: &[Valuation],
    today: NaiveDate,
) -> Vec<(NaiveDate, Decimal)> {
    savings
        .iter()
        .flat_map(|terms| movements_after(terms, valuations, today))
        .map(|m| (m.on, m.amount))
        .collect()
}

/// Vrai pour l'identifiant d'un paiement prévu qui vient d'un livret ou d'un prêt, et non de la page Paiements.
pub fn is_derived_payment(id: &PlannedPaymentId) -> bool {
    id.as_str().starts_with("livret-") || id.as_str().starts_with("pret-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use asset::AssetKind;
    use shared::Currency;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn asset() -> Asset {
        Asset {
            id: "livret".into(),
            name: "Livret A".into(),
            kind: AssetKind::SavingsBook,
            currency: Currency::Eur,
            bank_name: None,
            account_number: None,
        }
    }

    fn terms() -> Savings {
        Savings {
            asset_id: "livret".into(),
            annual_rate: Decimal::ZERO,
            monthly_deposit: Decimal::from(100),
            deposit_day: 5,
            ceiling: None,
            source_account_id: Some("compte".into()),
            pattern: Some("livret a".into()),
        }
    }

    fn manual(amount: i64, on: NaiveDate) -> Valuation {
        Valuation {
            id: shared::ValuationId::generate(),
            asset_id: "livret".into(),
            value: Money::new(Decimal::from(amount), Currency::Eur),
            valued_on: on,
        }
    }

    fn value_at(valuations: &[Valuation], on: NaiveDate) -> Option<Decimal> {
        valuations
            .iter()
            .filter(|v| v.valued_on <= on)
            .max_by_key(|v| v.valued_on)
            .map(|v| v.value.amount)
    }

    #[test]
    fn le_livret_grossit_a_chaque_versement_apres_la_derniere_valeur_saisie() {
        let valuations = [manual(1000, day(2026, 1, 10))];
        let all = with_estimated_valuations(&[asset()], &[terms()], &valuations, day(2026, 4, 30));
        assert_eq!(value_at(&all, day(2026, 1, 10)), Some(Decimal::from(1000)));
        assert_eq!(value_at(&all, day(2026, 2, 5)), Some(Decimal::from(1100)));
        assert_eq!(value_at(&all, day(2026, 4, 30)), Some(Decimal::from(1300)));
    }

    #[test]
    fn une_valeur_saisie_reprend_la_main() {
        let valuations = [
            manual(1000, day(2026, 1, 10)),
            manual(5000, day(2026, 3, 20)),
        ];
        let all = with_estimated_valuations(&[asset()], &[terms()], &valuations, day(2026, 5, 31));
        // Entre les deux saisies : estimé depuis la première ; après la seconde : depuis la seconde.
        assert_eq!(value_at(&all, day(2026, 3, 10)), Some(Decimal::from(1200)));
        assert_eq!(value_at(&all, day(2026, 3, 20)), Some(Decimal::from(5000)));
        assert_eq!(value_at(&all, day(2026, 5, 31)), Some(Decimal::from(5200)));
    }

    #[test]
    fn sans_valeur_saisie_rien_n_est_estime() {
        let all = with_estimated_valuations(&[asset()], &[terms()], &[], day(2026, 4, 30));
        assert!(all.is_empty());
        assert_eq!(estimate(&terms(), &[], day(2026, 4, 30)), None);
    }

    #[test]
    fn l_estimation_du_jour_donne_le_solde_et_les_interets_courus() {
        let mut rated = terms();
        rated.annual_rate = Decimal::from(24);
        rated.monthly_deposit = Decimal::ZERO;
        let result = estimate(&rated, &[manual(1000, day(2026, 1, 1))], day(2026, 2, 1)).unwrap();
        assert_eq!(result.balance, Decimal::from(1000));
        // Quinzaines du 16 janvier et du 1er février : 1 % de 1 000 € chacune.
        assert_eq!(result.accrued, Decimal::from(20));
    }

    #[test]
    fn le_plafond_atteint_est_signale() {
        let mut capped = terms();
        capped.ceiling = Some(Decimal::from(1250));
        let result = estimate(&capped, &[manual(1000, day(2026, 1, 1))], day(2026, 1, 2)).unwrap();
        // 1 000 + 100 + 100 = 1 200 ; le troisième versement (50 €) est incomplet : le plafond est atteint.
        assert_eq!(result.ceiling_reached_on, Some(day(2026, 3, 5)));
    }

    #[test]
    fn le_versement_devient_un_paiement_prevu_du_compte_source() {
        let valuations = [manual(1000, day(2026, 1, 1))];
        let payments = planned_payments(&[asset()], &[terms()], &valuations, day(2026, 1, 15));
        let payment = &payments[0];
        assert_eq!(payment.account_id, AssetId::from("compte"));
        assert_eq!(payment.direction, Direction::Out);
        assert_eq!(payment.pattern, "livret a");
        assert_eq!(payment.amount.steps[0].value.amount, Decimal::from(100));
        assert_eq!(payment.window.until, None);
        assert!(is_derived_payment(&payment.id));
    }

    #[test]
    fn sans_compte_ni_versement_pas_de_paiement_prevu() {
        let mut none = terms();
        none.source_account_id = None;
        none.pattern = None;
        assert!(planned_payments(&[asset()], &[none], &[], day(2026, 1, 15)).is_empty());
        let mut zero = terms();
        zero.monthly_deposit = Decimal::ZERO;
        assert!(planned_payments(&[asset()], &[zero], &[], day(2026, 1, 15)).is_empty());
    }

    #[test]
    fn les_versements_a_venir_ne_comptent_que_apres_aujourd_hui() {
        let valuations = [manual(1000, day(2026, 1, 1))];
        let changes = future_changes(&[terms()], &valuations, day(2026, 2, 10));
        assert!(changes.iter().all(|(d, _)| *d > day(2026, 2, 10)));
        assert_eq!(changes[0], (day(2026, 3, 5), Decimal::from(100)));
    }
}
