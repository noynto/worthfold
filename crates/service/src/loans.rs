//! Les prêts dans le patrimoine et les prévisions : des fonctions pures qui croisent les conditions d'un prêt
//! (`loan`), ses valorisations saisies à la main (`valuation`) et les paiements prévus (`recurrence`).
//!
//! Le principe : un prêt dont on connaît les conditions n'a plus besoin d'être valorisé à la main. Son capital restant
//! dû se calcule, échéance après échéance. Une valorisation saisie à la main (remboursement anticipé, renégociation)
//! l'emporte à sa date, et le tableau repart de là.

use asset::Asset;
use chrono::{Datelike, NaiveDate};
use loan::{Anchor, Installment, Loan};
use recurrence::{Amount, AmountStep, DayOfMonth, Direction, PlannedPayment, Schedule, Window};
use rust_decimal::Decimal;
use shared::{AssetId, Money, PlannedPaymentId};
use valuation::Valuation;

/// Les points de départ saisis à la main pour un prêt : une valorisation par date (la dernière saisie l'emporte),
/// du plus ancien au plus récent. Le capital se saisit en positif et s'enregistre en négatif.
fn anchors(asset_id: &AssetId, valuations: &[Valuation]) -> Vec<Anchor> {
    let mut by_day: Vec<Anchor> = Vec::new();
    for valuation in valuations.iter().filter(|v| &v.asset_id == asset_id) {
        let anchor = Anchor {
            on: valuation.valued_on,
            remaining: (-valuation.value.amount).max(Decimal::ZERO),
        };
        match by_day.iter_mut().find(|a| a.on == anchor.on) {
            Some(existing) => *existing = anchor,
            None => by_day.push(anchor),
        }
    }
    by_day.sort_by_key(|a| a.on);
    by_day
}

/// Les échéances d'un prêt telles qu'elles sont, compte tenu des valorisations saisies à la main : le tableau
/// d'origine jusqu'à la première, puis un tableau repartant de chacune jusqu'à la suivante.
pub fn installments(loan: &Loan, valuations: &[Valuation]) -> Vec<Installment> {
    let anchors = anchors(&loan.asset_id, valuations);
    let mut result: Vec<Installment> = Vec::new();
    let mut from: Option<Anchor> = None;
    for next in anchors.iter().map(Some).chain([None]) {
        let until = next.map(|a| a.on);
        result.extend(
            loan.schedule(from)
                .into_iter()
                .filter(|i| until.is_none_or(|on| i.due_on < on)),
        );
        from = next.copied();
    }
    result
}

/// Les valorisations de tous les actifs, plus, pour chaque prêt dont on connaît les conditions, celles que le
/// tableau d'amortissement donne jusqu'à `until` : le déblocage, puis une valeur après chaque échéance.
/// Une valeur saisie à la main reste, et l'emporte à sa date.
pub fn with_scheduled_valuations(
    assets: &[Asset],
    loans: &[Loan],
    valuations: &[Valuation],
    until: NaiveDate,
) -> Vec<Valuation> {
    let mut all = valuations.to_vec();
    for loan in loans {
        let Some(asset) = assets.iter().find(|a| a.id == loan.asset_id) else {
            continue;
        };
        let first_manual = anchors(&loan.asset_id, valuations).first().map(|a| a.on);
        let money = |remaining: Decimal| Money::new(-remaining, asset.currency);
        let synthetic = |on: NaiveDate, remaining: Decimal| Valuation {
            id: shared::ValuationId::generate(),
            asset_id: loan.asset_id.clone(),
            value: money(remaining),
            valued_on: on,
        };
        if loan.start_on() <= until && first_manual.is_none_or(|on| loan.start_on() < on) {
            all.push(synthetic(loan.start_on(), loan.principal));
        }
        all.extend(
            installments(loan, valuations)
                .into_iter()
                .filter(|i| i.due_on <= until)
                .map(|i| synthetic(i.due_on, i.remaining)),
        );
    }
    all
}

/// Le paiement prévu que représente un prêt : la mensualité (et l'assurance) prélevée sur son compte, du premier au
/// dernier prélèvement. Il passe par les mêmes rouages que les autres paiements : rapprochement avec les relevés,
/// calendrier, prévisions. Les prêts sans compte de prélèvement n'en ont pas.
pub fn planned_payments(
    assets: &[Asset],
    loans: &[Loan],
    valuations: &[Valuation],
) -> Vec<PlannedPayment> {
    loans
        .iter()
        .filter_map(|loan| {
            let (account_id, pattern) = (loan.debit_account_id.clone()?, loan.pattern.clone()?);
            let asset = assets.iter().find(|a| a.id == loan.asset_id)?;
            let rows = installments(loan, valuations);
            let (first, last) = (rows.first()?, rows.last()?);
            let money = |amount: Decimal| Money::new(amount, asset.currency);
            // Un palier par changement de mensualité : l'origine, puis chaque tableau repartant d'une valeur saisie.
            let mut steps: Vec<AmountStep> = Vec::new();
            for row in &rows {
                let total = row.payment + loan.insurance;
                let changed = steps.last().is_none_or(|s| s.value.amount != total);
                // La dernière échéance absorbe les arrondis : elle n'ouvre pas un palier (elle est à quelques centimes).
                if changed && (steps.is_empty() || row.number != last.number) {
                    steps.push(AmountStep {
                        from: row.due_on,
                        value: money(total),
                        margin: money(Decimal::ZERO),
                    });
                }
            }
            Some(PlannedPayment {
                id: PlannedPaymentId::from(format!("pret-{}", loan.asset_id)),
                label: format!("Prêt {}", asset.name),
                pattern,
                direction: Direction::Out,
                account_id,
                category_id: None,
                schedule: Schedule::Monthly {
                    day: DayOfMonth::Day(loan.first_payment_on.day()),
                },
                amount: Amount {
                    steps,
                    revision: None,
                    observed: false,
                },
                window: Window {
                    from: Some(first.due_on),
                    until: Some(last.due_on),
                    occurrences: None,
                },
            })
        })
        .collect()
}

/// Le capital que les échéances à venir (après `today`) rembourseront, par date : ce qui fait baisser la dette
/// sans appauvrir (la mensualité sort du compte, mais la dette diminue d'autant de capital).
pub fn principal_repaid_after(
    loans: &[Loan],
    valuations: &[Valuation],
    today: NaiveDate,
) -> Vec<(NaiveDate, Decimal)> {
    loans
        .iter()
        .flat_map(|loan| installments(loan, valuations))
        .filter(|i| i.due_on > today)
        .map(|i| (i.due_on, i.principal))
        .collect()
}

/// Le capital restant dû d'un prêt à une date, d'après son tableau. `None` avant le déblocage.
pub fn remaining_on(loan: &Loan, valuations: &[Valuation], on: NaiveDate) -> Option<Decimal> {
    let manual = anchors(&loan.asset_id, valuations)
        .into_iter()
        .rfind(|a| a.on <= on);
    let from_schedule = installments(loan, valuations)
        .into_iter()
        .rfind(|i| i.due_on <= on)
        .map(|i| (i.due_on, i.remaining))
        .or_else(|| (loan.start_on() <= on).then_some((loan.start_on(), loan.principal)));
    match (manual, from_schedule) {
        (Some(a), Some((d, _))) if a.on >= d => Some(a.remaining),
        (_, Some((_, remaining))) => Some(remaining),
        (Some(a), None) => Some(a.remaining),
        (None, None) => None,
    }
}

/// Les identifiants de prêts reconnus par un paiement prévu synthétique, pour ne pas les traiter comme les autres.
pub fn is_loan_payment(id: &PlannedPaymentId) -> bool {
    id.as_str().starts_with("pret-")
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
            id: "pret".into(),
            name: "Maison".into(),
            kind: AssetKind::Loan,
            currency: Currency::Eur,
            bank_name: None,
            account_number: None,
        }
    }

    fn loan() -> Loan {
        Loan {
            asset_id: "pret".into(),
            principal: Decimal::from(12_000),
            annual_rate: Decimal::ZERO,
            months: 12,
            first_payment_on: day(2026, 2, 5),
            insurance: Decimal::from(10),
            debit_account_id: Some("compte".into()),
            pattern: Some("pret maison".into()),
        }
    }

    fn manual(amount: i64, on: NaiveDate) -> Valuation {
        Valuation {
            id: shared::ValuationId::generate(),
            asset_id: "pret".into(),
            value: Money::new(Decimal::from(-amount), Currency::Eur),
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
    fn la_dette_baisse_a_chaque_echeance() {
        let all = with_scheduled_valuations(&[asset()], &[loan()], &[], day(2026, 11, 28));
        // Déblocage le 5 janvier : 12 000 dus. Après l'échéance du 5 novembre (la 10e) : 2 000.
        assert_eq!(
            value_at(&all, day(2026, 1, 5)),
            Some(Decimal::from(-12_000))
        );
        assert_eq!(
            value_at(&all, day(2026, 2, 5)),
            Some(Decimal::from(-11_000))
        );
        assert_eq!(
            value_at(&all, day(2026, 11, 28)),
            Some(Decimal::from(-2_000))
        );
        // Rien d'écrit pour le futur.
        assert!(all.iter().all(|v| v.valued_on <= day(2026, 11, 28)));
    }

    #[test]
    fn une_valeur_saisie_l_emporte_et_le_tableau_repart_de_la() {
        // Remboursement anticipé : il ne reste que 1 200 € dus au 20 mai (3 échéances passées, 9 à venir en théorie).
        let valuations = [manual(1_200, day(2026, 5, 20))];
        let all = with_scheduled_valuations(&[asset()], &[loan()], &valuations, day(2026, 11, 28));
        assert_eq!(
            value_at(&all, day(2026, 5, 20)),
            Some(Decimal::from(-1_200))
        );
        // Les mois d'après repartent de 1 200 € sur les échéances restantes (juin 2026 à janvier 2027) : 8 échéances.
        assert_eq!(value_at(&all, day(2026, 6, 5)), Some(Decimal::from(-1_050)));
        assert_eq!(value_at(&all, day(2026, 11, 28)), Some(Decimal::from(-300)));
    }

    #[test]
    fn avant_le_deblocage_aucune_dette() {
        let all = with_scheduled_valuations(&[asset()], &[loan()], &[], day(2025, 12, 31));
        assert!(all.is_empty());
    }

    #[test]
    fn le_paiement_prevu_porte_la_mensualite_et_l_assurance() {
        let payments = planned_payments(&[asset()], &[loan()], &[]);
        let payment = &payments[0];
        assert_eq!(payment.account_id, AssetId::from("compte"));
        assert_eq!(payment.pattern, "pret maison");
        assert_eq!(payment.direction, Direction::Out);
        // 1 000 € de capital + 10 € d'assurance, du 5 février 2026 au 5 janvier 2027.
        assert_eq!(payment.amount.steps[0].value.amount, Decimal::from(1_010));
        assert_eq!(payment.window.from, Some(day(2026, 2, 5)));
        assert_eq!(payment.window.until, Some(day(2027, 1, 5)));
        assert!(is_loan_payment(&payment.id));
    }

    #[test]
    fn un_pret_sans_compte_n_a_pas_de_paiement_prevu() {
        let mut free = loan();
        free.debit_account_id = None;
        free.pattern = None;
        assert!(planned_payments(&[asset()], &[free], &[]).is_empty());
    }

    #[test]
    fn le_capital_a_venir_ne_compte_que_les_echeances_futures() {
        let repaid = principal_repaid_after(&[loan()], &[], day(2026, 11, 28));
        // Restent le 5 décembre 2026 et le 5 janvier 2027 : 1 000 € chacune.
        assert_eq!(
            repaid,
            vec![
                (day(2026, 12, 5), Decimal::from(1_000)),
                (day(2027, 1, 5), Decimal::from(1_000))
            ]
        );
    }

    #[test]
    fn le_capital_restant_du_a_une_date() {
        assert_eq!(remaining_on(&loan(), &[], day(2026, 1, 4)), None);
        assert_eq!(
            remaining_on(&loan(), &[], day(2026, 3, 1)),
            Some(Decimal::from(11_000))
        );
        assert_eq!(
            remaining_on(&loan(), &[manual(500, day(2026, 3, 2))], day(2026, 3, 3)),
            Some(Decimal::from(500))
        );
    }
}
