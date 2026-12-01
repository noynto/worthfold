use std::sync::Arc;

use asset::{AssetKind, AssetProvider};
use loan::LoanProvider;
use recurrence::{Direction, RecurrenceProvider};
use rust_decimal::Decimal;
use savings::{Savings, SavingsProvider};
use shared::AssetId;

use crate::{NOT_FOUND, UseCaseError};

pub struct SaveSavings {
    pub asset_provider: Arc<dyn AssetProvider>,
    pub savings_provider: Arc<dyn SavingsProvider>,
    pub loan_provider: Arc<dyn LoanProvider>,
    pub recurrence_provider: Arc<dyn RecurrenceProvider>,
}

pub struct Command {
    pub asset_id: AssetId,
    pub annual_rate: Decimal,
    pub monthly_deposit: Decimal,
    pub deposit_day: u32,
    pub ceiling: Option<Decimal>,
    /// Le compte d'où part le versement, et le mot de son libellé (vides si on ne le rapproche pas).
    pub source_account_id: Option<AssetId>,
    pub pattern: String,
}

pub struct Output {
    pub savings: Savings,
    pub name: String,
}

impl SaveSavings {
    /// Enregistre les conditions d'un livret, ou remplace celles qui existent : sa valeur s'estime, se projette et son
    /// versement se rapproche des relevés à partir d'elles.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let asset = self
            .asset_provider
            .read(&command.asset_id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        if asset.kind != AssetKind::SavingsBook {
            return Err(UseCaseError::refusal(
                "Seul un livret d'épargne a des conditions : choisis ce type pour cet actif.",
            ));
        }
        // Sans versement régulier, ni compte ni mot : on les ignore plutôt que de refuser des champs remplis par habitude.
        let source = command
            .source_account_id
            .filter(|_| !command.monthly_deposit.is_zero());
        let pattern = source.is_some().then_some(command.pattern);
        let savings = Savings {
            asset_id: asset.id.clone(),
            annual_rate: command.annual_rate,
            monthly_deposit: command.monthly_deposit,
            deposit_day: command.deposit_day,
            ceiling: command.ceiling,
            source_account_id: source,
            pattern,
        }
        .validate()
        .map_err(UseCaseError::Refusal)?;
        if let Some(account_id) = &savings.source_account_id {
            let account = self
                .asset_provider
                .read(account_id)
                .await?
                .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
            if account.kind != AssetKind::BankAccount {
                return Err(UseCaseError::refusal(
                    "Le versement part d'un compte bancaire.",
                ));
            }
            if account.currency != asset.currency {
                return Err(UseCaseError::refusal(
                    "Le compte et le livret doivent avoir la même devise.",
                ));
            }
            // Deux paiements du même compte reconnus par le même mot se disputeraient les mêmes opérations.
            let pattern = savings.pattern.as_deref().unwrap_or_default();
            let taken_by_payment = self.recurrence_provider.read_all().await?.iter().any(|p| {
                &p.account_id == account_id
                    && p.direction == Direction::Out
                    && p.pattern.eq_ignore_ascii_case(pattern)
            });
            let taken_by_loan = self.loan_provider.read_all().await?.iter().any(|l| {
                l.debit_account_id.as_ref() == Some(account_id)
                    && l.pattern
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(pattern))
            });
            let taken_by_savings = self.savings_provider.read_all().await?.iter().any(|s| {
                s.asset_id != savings.asset_id
                    && s.source_account_id.as_ref() == Some(account_id)
                    && s.pattern
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(pattern))
            });
            if taken_by_payment || taken_by_loan || taken_by_savings {
                return Err(UseCaseError::refusal(
                    "Un autre paiement, prêt ou livret de ce compte reconnaît déjà ce mot : choisis-en un autre.",
                ));
            }
        }
        self.savings_provider.write(&savings).await?;
        Ok(Output {
            savings,
            name: asset.name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asset::Asset;
    use shared::Currency;
    use testing::{InMemoryAssets, InMemoryLoans, InMemoryRecurrence, InMemorySavings};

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
            asset_id: "livret".into(),
            annual_rate: Decimal::from(3),
            monthly_deposit: Decimal::from(200),
            deposit_day: 5,
            ceiling: Some(Decimal::from(22_950)),
            source_account_id: Some("compte".into()),
            pattern: " Livret A ".into(),
        }
    }

    fn use_case(store: Arc<InMemorySavings>) -> SaveSavings {
        SaveSavings {
            asset_provider: Arc::new(InMemoryAssets::with([
                asset("livret", AssetKind::SavingsBook),
                asset("compte", AssetKind::BankAccount),
                asset("pret", AssetKind::Loan),
            ])),
            savings_provider: store,
            loan_provider: Arc::new(InMemoryLoans::default()),
            recurrence_provider: Arc::new(InMemoryRecurrence::default()),
        }
    }

    #[tokio::test]
    async fn enregistre_puis_remplace_les_conditions() {
        let store = Arc::new(InMemorySavings::default());
        let case = use_case(store.clone());
        case.handle(command()).await.unwrap();
        let mut again = command();
        again.monthly_deposit = Decimal::from(300);
        case.handle(again).await.unwrap();

        let saved = store.read_all().await.unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].monthly_deposit, Decimal::from(300));
        assert_eq!(saved[0].pattern.as_deref(), Some("livret a"));
    }

    #[tokio::test]
    async fn refuse_ce_qui_n_est_pas_un_livret_ou_un_compte_qui_n_en_est_pas_un() {
        let case = use_case(Arc::new(InMemorySavings::default()));
        let mut not_savings = command();
        not_savings.asset_id = "compte".into();
        assert!(matches!(
            case.handle(not_savings).await,
            Err(UseCaseError::Refusal(_))
        ));

        let mut bad_source = command();
        bad_source.source_account_id = Some("pret".into());
        assert!(matches!(
            case.handle(bad_source).await,
            Err(UseCaseError::Refusal(_))
        ));
    }

    #[tokio::test]
    async fn sans_versement_le_compte_et_le_mot_sont_ignores() {
        let store = Arc::new(InMemorySavings::default());
        let mut none = command();
        none.monthly_deposit = Decimal::ZERO;
        use_case(store.clone()).handle(none).await.unwrap();
        let saved = store.read_all().await.unwrap();
        assert_eq!(saved[0].source_account_id, None);
        assert_eq!(saved[0].pattern, None);
    }

    #[tokio::test]
    async fn refuse_un_mot_deja_pris_par_un_autre_livret() {
        let other = Savings {
            asset_id: "autre".into(),
            annual_rate: Decimal::ONE,
            monthly_deposit: Decimal::from(50),
            deposit_day: 1,
            ceiling: None,
            source_account_id: Some("compte".into()),
            pattern: Some("livret a".into()),
        };
        let case = use_case(Arc::new(InMemorySavings::with([other])));
        assert!(matches!(
            case.handle(command()).await,
            Err(UseCaseError::Refusal(_))
        ));
    }
}
