//! Domaine des prêts : les conditions d'un crédit (capital, taux, durée) et son tableau d'amortissement.
//!
//! Un prêt est un [actif](asset::Asset) de type « dette ». Ses `Loan` en sont les conditions : de là, une fonction
//! pure ([`Loan::schedule`]) déplie les échéances, avec pour chacune les intérêts, le capital remboursé et le
//! capital restant dû. Taux fixe, mensualité constante, échéance le même jour chaque mois.

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use shared::AssetId;

/// Les conditions d'un prêt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loan {
    /// L'actif (de type prêt) dont ce sont les conditions.
    pub asset_id: AssetId,
    /// Le capital emprunté, en positif.
    pub principal: Decimal,
    /// Le taux annuel hors assurance, en pourcentage : `3.5` pour 3,5 %.
    pub annual_rate: Decimal,
    /// La durée, en mois : le nombre d'échéances.
    pub months: u32,
    /// La date de la première échéance ; les suivantes tombent le même jour du mois (le dernier jour d'un mois plus court).
    pub first_payment_on: NaiveDate,
    /// L'assurance emprunteur, par mois, en positif (zéro si elle est comprise ailleurs ou absente).
    pub insurance: Decimal,
    /// Le compte bancaire où l'échéance est prélevée, pour la reconnaître dans les relevés et la prévoir.
    pub debit_account_id: Option<AssetId>,
    /// Le mot du libellé bancaire qui la reconnaît (« pret immo »). Toujours présent avec le compte.
    pub pattern: Option<String>,
}

/// Le capital restant dû connu à une date, qui sert de nouveau point de départ au tableau : une valorisation
/// saisie à la main (remboursement anticipé, renégociation) l'emporte sur le calcul.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    pub on: NaiveDate,
    /// En positif.
    pub remaining: Decimal,
}

/// Une échéance du tableau d'amortissement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Installment {
    /// Son rang dans le prêt, à partir de 1.
    pub number: u32,
    pub due_on: NaiveDate,
    /// Ce qui est remboursé à la banque : intérêts et capital, sans l'assurance.
    pub payment: Decimal,
    pub interest: Decimal,
    pub principal: Decimal,
    /// Le capital restant dû après cette échéance.
    pub remaining: Decimal,
}

fn cents(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// Le premier jour du mois, `k` mois après celui de `date`.
fn month_plus(date: NaiveDate, k: u32) -> NaiveDate {
    let index = date.year() * 12 + date.month0() as i32 + k as i32;
    NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1)
        .expect("le mois existe")
}

fn last_day(month: NaiveDate) -> u32 {
    month_plus(month, 1)
        .pred_opt()
        .expect("le jour précédent existe")
        .day()
}

/// La mensualité constante d'un capital remboursé en `n` échéances au taux annuel `rate` (en %).
fn annuity(capital: Decimal, rate: Decimal, n: u32) -> Decimal {
    if n == 0 {
        return Decimal::ZERO;
    }
    let monthly = rate / Decimal::from(1200);
    if monthly.is_zero() {
        return cents(capital / Decimal::from(n));
    }
    let growth = (0..n).fold(Decimal::ONE, |acc, _| acc * (Decimal::ONE + monthly));
    cents(capital * monthly * growth / (growth - Decimal::ONE))
}

impl Loan {
    pub const MAX_MONTHS: u32 = 600;

    /// Les conditions vérifiées, ou le refus en français.
    pub fn validate(mut self) -> Result<Self, String> {
        if self.principal <= Decimal::ZERO {
            return Err("Le capital emprunté doit être supérieur à zéro.".into());
        }
        if self.annual_rate.is_sign_negative() || self.annual_rate > Decimal::from(100) {
            return Err("Le taux doit être compris entre 0 % et 100 %.".into());
        }
        if !(1..=Self::MAX_MONTHS).contains(&self.months) {
            return Err(format!(
                "La durée doit être de 1 à {} mois.",
                Self::MAX_MONTHS
            ));
        }
        if self.insurance.is_sign_negative() {
            return Err("L'assurance ne peut pas être négative.".into());
        }
        let pattern = self
            .pattern
            .take()
            .map(|p| p.trim().to_lowercase())
            .filter(|p| !p.is_empty());
        match (&self.debit_account_id, &pattern) {
            (Some(_), None) => {
                return Err(
                    "Pour reconnaître l'échéance dans les relevés, indique un mot de son libellé."
                        .into(),
                );
            }
            (None, Some(_)) => {
                return Err("Choisis le compte où l'échéance est prélevée.".into());
            }
            _ => {}
        }
        self.pattern = pattern;
        Ok(self)
    }

    /// La date de l'échéance `number` (à partir de 1).
    pub fn due_on(&self, number: u32) -> NaiveDate {
        let month = month_plus(self.first_payment_on, number - 1);
        month
            .with_day(self.first_payment_on.day().min(last_day(month)))
            .expect("jour borné")
    }

    /// La date du déblocage supposée : un mois avant la première échéance. Le capital est dû dès ce jour.
    pub fn start_on(&self) -> NaiveDate {
        let month = month_plus(self.first_payment_on, 0);
        let previous = if month.month() == 1 {
            NaiveDate::from_ymd_opt(month.year() - 1, 12, 1)
        } else {
            NaiveDate::from_ymd_opt(month.year(), month.month() - 1, 1)
        }
        .expect("le mois précédent existe");
        previous
            .with_day(self.first_payment_on.day().min(last_day(previous)))
            .expect("jour borné")
    }

    /// La mensualité d'après les conditions d'origine (intérêts et capital, sans l'assurance).
    pub fn monthly_payment(&self) -> Decimal {
        annuity(self.principal, self.annual_rate, self.months)
    }

    /// Le tableau d'amortissement. Avec une `anchor`, il repart du capital qu'elle donne : seules les échéances
    /// postérieures à sa date restent, et la mensualité est recalculée sur leur nombre.
    pub fn schedule(&self, anchor: Option<Anchor>) -> Vec<Installment> {
        let numbers: Vec<u32> = (1..=self.months)
            .filter(|&n| anchor.is_none_or(|a| self.due_on(n) > a.on))
            .collect();
        let mut balance = anchor.map_or(self.principal, |a| a.remaining);
        let payment = annuity(balance, self.annual_rate, numbers.len() as u32);
        let monthly_rate = self.annual_rate / Decimal::from(1200);
        let last = numbers.last().copied();
        numbers
            .into_iter()
            .map(|number| {
                let interest = cents(balance * monthly_rate);
                // La dernière échéance solde le prêt : elle absorbe les arrondis.
                let (payment, principal) = if Some(number) == last {
                    (balance + interest, balance)
                } else {
                    (payment, payment - interest)
                };
                balance -= principal;
                Installment {
                    number,
                    due_on: self.due_on(number),
                    payment,
                    interest,
                    principal,
                    remaining: balance,
                }
            })
            .collect()
    }
}

#[async_trait]
pub trait LoanProvider: Send + Sync {
    async fn read_all(&self) -> anyhow::Result<Vec<Loan>>;
    async fn read(&self, asset_id: &AssetId) -> anyhow::Result<Option<Loan>>;
    /// Crée les conditions du prêt, ou remplace celles qui existent.
    async fn write(&self, loan: &Loan) -> anyhow::Result<()>;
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

    fn loan() -> Loan {
        Loan {
            asset_id: "pret".into(),
            principal: Decimal::from(200_000),
            annual_rate: dec("3.5"),
            months: 240,
            first_payment_on: day(2024, 1, 5),
            insurance: dec("25"),
            debit_account_id: Some("compte".into()),
            pattern: Some("pret immo".into()),
        }
    }

    #[test]
    fn la_mensualite_d_un_pret_classique() {
        // 200 000 € à 3,5 % sur 20 ans : 1 159,92 € par mois.
        assert_eq!(loan().monthly_payment(), dec("1159.92"));
    }

    #[test]
    fn le_tableau_solde_exactement_le_pret() {
        let schedule = loan().schedule(None);
        assert_eq!(schedule.len(), 240);
        assert_eq!(schedule[0].interest, dec("583.33"));
        assert_eq!(schedule[0].principal, dec("576.59"));
        assert_eq!(schedule[0].remaining, dec("199423.41"));
        assert_eq!(schedule[239].remaining, Decimal::ZERO);
        let repaid: Decimal = schedule.iter().map(|i| i.principal).sum();
        assert_eq!(repaid, Decimal::from(200_000));
    }

    #[test]
    fn un_pret_a_taux_zero_se_divise_en_parts_egales() {
        let mut free = loan();
        free.annual_rate = Decimal::ZERO;
        free.principal = Decimal::from(1200);
        free.months = 12;
        let schedule = free.schedule(None);
        assert!(schedule.iter().all(|i| i.interest.is_zero()));
        assert_eq!(schedule[0].payment, Decimal::from(100));
        assert_eq!(schedule[11].remaining, Decimal::ZERO);
    }

    #[test]
    fn les_echeances_gardent_le_jour_et_ne_sautent_aucun_mois() {
        let mut end_of_month = loan();
        end_of_month.first_payment_on = day(2024, 1, 31);
        assert_eq!(end_of_month.due_on(2), day(2024, 2, 29));
        assert_eq!(end_of_month.due_on(3), day(2024, 3, 31));
        assert_eq!(end_of_month.due_on(13), day(2025, 1, 31));
        assert_eq!(end_of_month.start_on(), day(2023, 12, 31));
    }

    #[test]
    fn une_valorisation_saisie_a_la_main_redonne_le_point_de_depart() {
        // Remboursement anticipé : 100 000 € restent dus au 20 janvier 2030.
        let anchor = Anchor {
            on: day(2030, 1, 20),
            remaining: Decimal::from(100_000),
        };
        let schedule = loan().schedule(Some(anchor));
        // Les échéances jusqu au 5 janvier 2030 sont passées : le tableau repart de février 2030.
        assert!(schedule[0].due_on > anchor.on);
        assert_eq!(schedule[0].due_on, day(2030, 2, 5));
        assert_eq!(schedule.last().unwrap().remaining, Decimal::ZERO);
        let repaid: Decimal = schedule.iter().map(|i| i.principal).sum();
        assert_eq!(repaid, Decimal::from(100_000));
    }

    #[test]
    fn un_point_de_depart_apres_la_fin_ne_laisse_aucune_echeance() {
        let anchor = Anchor {
            on: day(2050, 1, 1),
            remaining: Decimal::ZERO,
        };
        assert!(loan().schedule(Some(anchor)).is_empty());
    }

    #[test]
    fn refuse_des_conditions_incoherentes() {
        let mut bad = loan();
        bad.principal = Decimal::ZERO;
        assert!(bad.validate().is_err());

        let mut bad = loan();
        bad.months = 0;
        assert!(bad.validate().is_err());

        let mut bad = loan();
        bad.annual_rate = Decimal::from(-1);
        assert!(bad.validate().is_err());

        let mut bad = loan();
        bad.pattern = None; // un compte sans mot
        assert!(bad.validate().is_err());

        let mut bad = loan();
        bad.debit_account_id = None; // un mot sans compte
        assert!(bad.validate().is_err());
    }

    #[test]
    fn nettoie_le_mot_du_libelle() {
        let mut spaced = loan();
        spaced.pattern = Some("  PRET Immo ".into());
        assert_eq!(
            spaced.validate().unwrap().pattern.as_deref(),
            Some("pret immo")
        );
    }
}
