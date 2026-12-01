use std::sync::Arc;

use asset::{AssetKind, AssetProvider};
use chrono::NaiveDate;
use loan::{Loan, LoanProvider};
use recurrence::{Direction, RecurrenceProvider};
use rust_decimal::Decimal;
use savings::SavingsProvider;
use shared::AssetId;

use crate::{NOT_FOUND, UseCaseError};

pub struct SaveLoan {
    pub asset_provider: Arc<dyn AssetProvider>,
    pub loan_provider: Arc<dyn LoanProvider>,
    pub savings_provider: Arc<dyn SavingsProvider>,
    pub recurrence_provider: Arc<dyn RecurrenceProvider>,
}

pub struct Command {
    pub asset_id: AssetId,
    pub principal: Decimal,
    pub annual_rate: Decimal,
    pub months: u32,
    pub first_payment_on: NaiveDate,
    pub insurance: Decimal,
    /// Le compte où l'échéance est prélevée, et le mot de son libellé (tous deux vides si on ne la rapproche pas).
    pub debit_account_id: Option<AssetId>,
    pub pattern: String,
}

pub struct Output {
    pub loan: Loan,
    pub name: String,
}

impl SaveLoan {
    /// Enregistre les conditions d'un prêt, ou remplace celles qui existent : le capital restant dû, les
    /// prévisions et le rapprochement se calculent désormais à partir d'elles.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let asset = self
            .asset_provider
            .read(&command.asset_id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        if asset.kind != AssetKind::Loan {
            return Err(UseCaseError::refusal(
                "Seul un prêt a des conditions : choisis le type « Prêt » pour cet actif.",
            ));
        }
        // Sans compte de prélèvement, le mot n'a pas de sens : on l'ignore plutôt que de refuser un champ rempli par habitude.
        let pattern = command
            .debit_account_id
            .is_some()
            .then_some(command.pattern);
        let loan = Loan {
            asset_id: asset.id.clone(),
            principal: command.principal,
            annual_rate: command.annual_rate,
            months: command.months,
            first_payment_on: command.first_payment_on,
            insurance: command.insurance,
            debit_account_id: command.debit_account_id,
            pattern,
        }
        .validate()
        .map_err(UseCaseError::Refusal)?;
        if let Some(account_id) = &loan.debit_account_id {
            let account = self
                .asset_provider
                .read(account_id)
                .await?
                .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
            if account.kind != AssetKind::BankAccount {
                return Err(UseCaseError::refusal(
                    "L'échéance se prélève sur un compte bancaire.",
                ));
            }
            if account.currency != asset.currency {
                return Err(UseCaseError::refusal(
                    "Le compte et le prêt doivent avoir la même devise.",
                ));
            }
            // Deux paiements du même compte reconnus par le même mot se disputeraient les mêmes opérations.
            let pattern = loan.pattern.as_deref().unwrap_or_default();
            if self.recurrence_provider.read_all().await?.iter().any(|p| {
                &p.account_id == account_id
                    && p.direction == Direction::Out
                    && p.pattern.eq_ignore_ascii_case(pattern)
            }) {
                return Err(UseCaseError::refusal(
                    "Un paiement prévu ou un livret de ce compte reconnaît déjà ce mot : choisis-en un autre (ou supprime ce paiement : l'échéance du prêt le remplace).",
                ));
            }
        }
        self.loan_provider.write(&loan).await?;
        Ok(Output {
            loan,
            name: asset.name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asset::Asset;
    use shared::Currency;
    use testing::{InMemoryAssets, InMemoryLoans, InMemoryRecurrence};

    fn asset(id: &str, kind: AssetKind) -> Asset {
        Asset {
            id: id.into(),
            name: id.into(),
            kind,
            currency: Currency::Eur,
            bank_name: None,
            account_number: None,
        }
    }

    fn command() -> Command {
        Command {
            asset_id: "pret".into(),
            principal: Decimal::from(10_000),
            annual_rate: Decimal::from(3),
            months: 60,
            first_payment_on: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            insurance: Decimal::ZERO,
            debit_account_id: Some("compte".into()),
            pattern: " Pret Auto ".into(),
        }
    }

    fn use_case(loans: Arc<InMemoryLoans>) -> SaveLoan {
        SaveLoan {
            asset_provider: Arc::new(InMemoryAssets::with([
                asset("pret", AssetKind::Loan),
                asset("compte", AssetKind::BankAccount),
                asset("livret", AssetKind::SavingsBook),
            ])),
            loan_provider: loans,
            savings_provider: Arc::new(testing::InMemorySavings::default()),
            recurrence_provider: Arc::new(InMemoryRecurrence::default()),
        }
    }

    #[tokio::test]
    async fn enregistre_puis_remplace_les_conditions() {
        let loans = Arc::new(InMemoryLoans::default());
        let case = use_case(loans.clone());
        case.handle(command()).await.unwrap();
        let mut again = command();
        again.months = 48;
        case.handle(again).await.unwrap();

        let saved = loans.read_all().await.unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].months, 48);
        assert_eq!(saved[0].pattern.as_deref(), Some("pret auto"));
    }

    #[tokio::test]
    async fn refuse_ce_qui_n_est_pas_un_pret_ou_un_compte_qui_n_en_est_pas_un() {
        let case = use_case(Arc::new(InMemoryLoans::default()));
        let mut not_loan = command();
        not_loan.asset_id = "compte".into();
        assert!(matches!(
            case.handle(not_loan).await,
            Err(UseCaseError::Refusal(_))
        ));

        let mut bad_account = command();
        bad_account.debit_account_id = Some("livret".into());
        assert!(matches!(
            case.handle(bad_account).await,
            Err(UseCaseError::Refusal(_))
        ));
    }

    #[tokio::test]
    async fn accepte_un_pret_sans_compte_de_prelevement() {
        let loans = Arc::new(InMemoryLoans::default());
        let mut free = command();
        free.debit_account_id = None;
        free.pattern = String::new();
        use_case(loans.clone()).handle(free).await.unwrap();
        let saved = loans.read_all().await.unwrap();
        assert_eq!(saved[0].debit_account_id, None);
        assert_eq!(saved[0].pattern, None);
    }

    #[tokio::test]
    async fn refuse_un_mot_deja_pris_par_un_paiement_prevu() {
        use recurrence::{Amount, AmountStep, DayOfMonth, PlannedPayment, Schedule, Window};
        use shared::{Money, PlannedPaymentId};
        let eur = |n| Money::new(Decimal::from(n), Currency::Eur);
        let existing = PlannedPayment {
            id: PlannedPaymentId::generate(),
            label: "Prêt auto".into(),
            pattern: "pret auto".into(),
            direction: Direction::Out,
            account_id: "compte".into(),
            category_id: None,
            schedule: Schedule::Monthly {
                day: DayOfMonth::Day(5),
            },
            amount: Amount {
                steps: vec![AmountStep {
                    from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                    value: eur(200),
                    margin: eur(0),
                }],
                revision: None,
                observed: false,
            },
            window: Window::default(),
        };
        let case = SaveLoan {
            recurrence_provider: Arc::new(InMemoryRecurrence::with([existing])),
            ..use_case(Arc::new(InMemoryLoans::default()))
        };
        assert!(matches!(
            case.handle(command()).await,
            Err(UseCaseError::Refusal(_))
        ));
    }
}
