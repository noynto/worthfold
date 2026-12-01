//! Domaine de l'épargne : les conditions d'un livret (taux, versement régulier, plafond) et l'estimation de sa valeur.
//!
//! Un livret est un [actif](asset::Asset) de type « livret d'épargne », valorisé à la main. Ses `Savings` en sont les
//! conditions : de là, une fonction pure ([`Savings::simulate`]) estime ce que le livret devient après la dernière
//! valeur saisie, versement après versement, et les intérêts à leur date de versement.
//!
//! Les intérêts suivent la règle des livrets réglementés (Livret A, LDDS, LEP) : calculés **par quinzaine**, au
//! taux proportionnel (`taux / 24` par quinzaine), sur le solde que le livret avait au début de la quinzaine, puis
//! **ajoutés au capital le 31 décembre**. Un dépôt compte à partir de la quinzaine qui suit son jour (un dépôt le 5
//! porte intérêt dès le 16, un dépôt le 20 dès le 1er du mois suivant).

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use shared::AssetId;

/// Les conditions d'un livret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Savings {
    /// L'actif (de type livret d'épargne) dont ce sont les conditions.
    pub asset_id: AssetId,
    /// Le taux annuel, en pourcentage : `1.5` pour 1,5 %.
    pub annual_rate: Decimal,
    /// Le versement régulier, par mois, en positif (zéro : aucun).
    pub monthly_deposit: Decimal,
    /// Le jour du mois du versement (1 à 31 ; dans un mois plus court, le dernier jour).
    pub deposit_day: u32,
    /// Le plafond de dépôt du livret : les versements s'arrêtent quand il est atteint (les intérêts, eux, le dépassent).
    pub ceiling: Option<Decimal>,
    /// Le compte bancaire d'où part le versement, pour le reconnaître dans les relevés et le prévoir.
    pub source_account_id: Option<AssetId>,
    /// Le mot du libellé du virement (« livret a »). Toujours présent avec le compte.
    pub pattern: Option<String>,
}

/// Le solde connu à une date (une valorisation saisie à la main) : le point de départ de l'estimation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    pub on: NaiveDate,
    pub balance: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementKind {
    /// Un versement régulier.
    Deposit,
    /// Les intérêts de l'année, ajoutés au capital le 31 décembre.
    Interest,
}

/// Ce qui change le solde du livret après le point de départ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Movement {
    pub on: NaiveDate,
    pub kind: MovementKind,
    pub amount: Decimal,
}

/// Le résultat d'une estimation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulation {
    /// Les versements et les intérêts versés, dans l'ordre des dates.
    pub movements: Vec<Movement>,
    /// Les intérêts déjà gagnés depuis le dernier 31 décembre, qui ne seront versés qu'à la fin de l'année.
    pub accrued: Decimal,
}

impl Simulation {
    /// Le solde (versements et intérêts versés compris) à une date.
    pub fn balance_on(&self, anchor: Anchor, on: NaiveDate) -> Decimal {
        anchor.balance
            + self
                .movements
                .iter()
                .filter(|m| m.on <= on)
                .map(|m| m.amount)
                .sum::<Decimal>()
    }
}

fn cents(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

fn first_of_month(date: NaiveDate) -> NaiveDate {
    date.with_day(1).expect("le premier existe")
}

fn next_month(date: NaiveDate) -> NaiveDate {
    let first = first_of_month(date);
    if first.month() == 12 {
        NaiveDate::from_ymd_opt(first.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1)
    }
    .expect("le mois suivant existe")
}

fn last_day(month: NaiveDate) -> u32 {
    next_month(month).pred_opt().expect("jour précédent").day()
}

/// À partir de quand un dépôt porte intérêt : la quinzaine qui suit son jour.
fn eligible_from(deposit_on: NaiveDate) -> NaiveDate {
    if deposit_on.day() <= 15 {
        first_of_month(deposit_on)
            .with_day(16)
            .expect("le 16 existe")
    } else {
        next_month(deposit_on)
    }
}

/// L'ordre des événements d'une même date : les intérêts d'une quinzaine se calculent avant un dépôt de ce jour,
/// qui ne compte qu'à la quinzaine suivante ; le versement du 31 décembre vient après.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Accrue,
    Deposit,
    Credit,
}

impl Savings {
    pub const MAX_CEILING: u32 = 1_000_000_000;

    /// Les conditions vérifiées, ou le refus en français.
    pub fn validate(mut self) -> Result<Self, String> {
        if self.annual_rate.is_sign_negative() || self.annual_rate > Decimal::from(100) {
            return Err("Le taux doit être compris entre 0 % et 100 %.".into());
        }
        if self.monthly_deposit.is_sign_negative() {
            return Err("Le versement ne peut pas être négatif.".into());
        }
        if !(1..=31).contains(&self.deposit_day) {
            return Err("Le jour du versement doit être compris entre 1 et 31.".into());
        }
        if self.ceiling.is_some_and(|c| c <= Decimal::ZERO) {
            return Err("Le plafond doit être supérieur à zéro.".into());
        }
        let pattern = self
            .pattern
            .take()
            .map(|p| p.trim().to_lowercase())
            .filter(|p| !p.is_empty());
        match (&self.source_account_id, &pattern) {
            (Some(_), None) => {
                return Err(
                    "Pour reconnaître le versement dans les relevés, indique un mot de son libellé."
                        .into(),
                );
            }
            (None, Some(_)) => return Err("Choisis le compte d'où part le versement.".into()),
            _ => {}
        }
        self.pattern = pattern;
        Ok(self)
    }

    /// La date du versement du mois de `month`.
    fn deposit_date(&self, month: NaiveDate) -> NaiveDate {
        first_of_month(month)
            .with_day(self.deposit_day.min(last_day(month)))
            .expect("jour borné")
    }

    /// Estime le livret après `anchor`, jusqu'à `until` (inclus) : les versements, les intérêts versés le 31 décembre,
    /// et les intérêts déjà gagnés mais pas encore versés à `until`.
    ///
    /// Approximation : l'estimation part de `anchor`, donc les intérêts gagnés avant ce point dans l'année en cours sont
    /// ignorés, et le solde saisi compte en entier dès la quinzaine suivante.
    pub fn simulate(&self, anchor: Anchor, until: NaiveDate) -> Simulation {
        let mut events: Vec<(NaiveDate, Step)> = Vec::new();
        let mut month = first_of_month(anchor.on);
        while month <= until {
            for start in [month, month.with_day(16).expect("le 16 existe")] {
                if start > anchor.on && start <= until {
                    events.push((start, Step::Accrue));
                }
            }
            if !self.monthly_deposit.is_zero() {
                let date = self.deposit_date(month);
                if date > anchor.on && date <= until {
                    events.push((date, Step::Deposit));
                }
            }
            if month.month() == 12 {
                let end = month.with_day(31).expect("le 31 décembre existe");
                if end > anchor.on && end <= until {
                    events.push((end, Step::Credit));
                }
            }
            month = next_month(month);
        }
        events.sort();

        let (mut balance, mut eligible, mut accrued) =
            (anchor.balance, anchor.balance, Decimal::ZERO);
        // Les dépôts et intérêts versés qui ne portent pas encore intérêt : (date d'effet, montant).
        let mut pending: Vec<(NaiveDate, Decimal)> = Vec::new();
        let mut movements = Vec::new();
        for (date, step) in events {
            match step {
                Step::Accrue => {
                    pending.retain(|(from, amount)| {
                        if *from <= date {
                            eligible += amount;
                            false
                        } else {
                            true
                        }
                    });
                    accrued += eligible * self.annual_rate / Decimal::from(2400);
                }
                Step::Deposit => {
                    let room = self
                        .ceiling
                        .map_or(self.monthly_deposit, |c| (c - balance).max(Decimal::ZERO));
                    let amount = self.monthly_deposit.min(room);
                    if amount > Decimal::ZERO {
                        balance += amount;
                        pending.push((eligible_from(date), amount));
                        movements.push(Movement {
                            on: date,
                            kind: MovementKind::Deposit,
                            amount,
                        });
                    }
                }
                Step::Credit => {
                    let interest = cents(accrued);
                    accrued = Decimal::ZERO;
                    if interest > Decimal::ZERO {
                        balance += interest;
                        pending.push((next_month(date), interest));
                        movements.push(Movement {
                            on: date,
                            kind: MovementKind::Interest,
                            amount: interest,
                        });
                    }
                }
            }
        }
        Simulation {
            movements,
            accrued: cents(accrued),
        }
    }
}

#[async_trait]
pub trait SavingsProvider: Send + Sync {
    async fn read_all(&self) -> anyhow::Result<Vec<Savings>>;
    async fn read(&self, asset_id: &AssetId) -> anyhow::Result<Option<Savings>>;
    /// Crée les conditions du livret, ou remplace celles qui existent.
    async fn write(&self, savings: &Savings) -> anyhow::Result<()>;
    async fn delete(&self, asset_id: &AssetId) -> anyhow::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn dec(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn livret() -> Savings {
        Savings {
            asset_id: "livret".into(),
            annual_rate: dec("2.4"),
            monthly_deposit: Decimal::ZERO,
            deposit_day: 5,
            ceiling: None,
            source_account_id: None,
            pattern: None,
        }
    }

    fn anchor(balance: i64) -> Anchor {
        Anchor {
            on: day(2026, 1, 1),
            balance: Decimal::from(balance),
        }
    }

    #[test]
    fn un_livret_sans_versement_verse_ses_interets_le_31_decembre() {
        // 10 000 € à 2,4 % : 24 quinzaines de 10 € (le premier jour est celui du point de départ, la quinzaine
        // du 1er janvier n'est donc pas comptée : 23 quinzaines).
        let result = livret().simulate(anchor(10_000), day(2026, 12, 31));
        assert_eq!(result.movements.len(), 1);
        let interest = result.movements[0];
        assert_eq!(interest.kind, MovementKind::Interest);
        assert_eq!(interest.on, day(2026, 12, 31));
        assert_eq!(interest.amount, Decimal::from(230));
        assert_eq!(result.accrued, Decimal::ZERO);
    }

    #[test]
    fn avant_le_31_decembre_les_interets_sont_courus_mais_pas_verses() {
        // Du 16 janvier au 1er juillet : 12 quinzaines (16/1, 1/2, 16/2 … 1/7 = 12) de 10 €.
        let result = livret().simulate(anchor(10_000), day(2026, 7, 1));
        assert!(result.movements.is_empty());
        assert_eq!(result.accrued, Decimal::from(120));
    }

    #[test]
    fn un_versement_porte_interet_a_partir_de_la_quinzaine_suivante() {
        let mut regular = livret();
        regular.annual_rate = Decimal::from(24); // 1 % par quinzaine : facile à suivre
        regular.monthly_deposit = Decimal::from(1000);
        regular.deposit_day = 5; // porte intérêt dès le 16
        let result = regular.simulate(
            Anchor {
                on: day(2026, 1, 1),
                balance: Decimal::ZERO,
            },
            day(2026, 2, 1),
        );
        // Versement du 5 janvier (1 000 €), compté dès le 16 janvier : intérêts du 16/1 (10 €) et du 1/2 (10 €).
        let deposits: Vec<_> = result.movements.iter().map(|m| (m.on, m.amount)).collect();
        assert_eq!(deposits, vec![(day(2026, 1, 5), Decimal::from(1000))]);
        assert_eq!(result.accrued, Decimal::from(20));
    }

    #[test]
    fn un_versement_tardif_ne_compte_que_le_mois_suivant() {
        let mut late = livret();
        late.annual_rate = Decimal::from(24);
        late.monthly_deposit = Decimal::from(1000);
        late.deposit_day = 20; // porte intérêt dès le 1er février
        let from_zero = Anchor {
            on: day(2026, 1, 1),
            balance: Decimal::ZERO,
        };
        // Jusqu'au 31 janvier : seule la quinzaine du 16 janvier a couru, sans le dépôt du 20.
        assert_eq!(
            late.simulate(from_zero, day(2026, 1, 31)).accrued,
            Decimal::ZERO
        );
        // Le 1er février, le dépôt entre dans le calcul : 1 % de 1 000 €.
        assert_eq!(
            late.simulate(from_zero, day(2026, 2, 1)).accrued,
            Decimal::from(10)
        );
    }

    #[test]
    fn le_plafond_arrete_les_versements() {
        let mut capped = livret();
        capped.annual_rate = Decimal::ZERO;
        capped.monthly_deposit = Decimal::from(1000);
        capped.ceiling = Some(Decimal::from(2500));
        let result = capped.simulate(anchor(1000), day(2026, 6, 30));
        let amounts: Vec<_> = result.movements.iter().map(|m| m.amount).collect();
        // 1 000 de départ, plafond 2 500 : un versement entier, puis 500, puis plus rien.
        assert_eq!(amounts, vec![Decimal::from(1000), Decimal::from(500)]);
    }

    #[test]
    fn les_interets_versus_portent_interet_l_annee_suivante() {
        let mut one = livret();
        one.annual_rate = Decimal::from(24);
        let result = one.simulate(anchor(1000), day(2027, 1, 1));
        let credit = result
            .movements
            .iter()
            .find(|m| m.kind == MovementKind::Interest)
            .unwrap();
        // 23 quinzaines à 1 % de 1 000 € = 230 € (pas de capitalisation en cours d'année).
        assert_eq!(credit.amount, Decimal::from(230));
        // Le 1er janvier 2027, les intérêts versés (230 €) portent intérêt : 1 % de 1 230 = 12,30 €.
        assert_eq!(result.accrued, dec("12.30"));
    }

    #[test]
    fn le_solde_estime_a_une_date() {
        let mut regular = livret();
        regular.annual_rate = Decimal::ZERO;
        regular.monthly_deposit = Decimal::from(100);
        let result = regular.simulate(anchor(500), day(2026, 3, 31));
        assert_eq!(
            result.balance_on(anchor(500), day(2026, 3, 31)),
            Decimal::from(800)
        );
        assert_eq!(
            result.balance_on(anchor(500), day(2026, 2, 28)),
            Decimal::from(700)
        );
    }

    #[test]
    fn refuse_des_conditions_incoherentes() {
        let mut bad = livret();
        bad.annual_rate = Decimal::from(-1);
        assert!(bad.validate().is_err());

        let mut bad = livret();
        bad.deposit_day = 0;
        assert!(bad.validate().is_err());

        let mut bad = livret();
        bad.ceiling = Some(Decimal::ZERO);
        assert!(bad.validate().is_err());

        let mut bad = livret();
        bad.source_account_id = Some("compte".into()); // un compte sans mot
        assert!(bad.validate().is_err());

        let mut bad = livret();
        bad.pattern = Some("livret".into()); // un mot sans compte
        assert!(bad.validate().is_err());
    }
}
