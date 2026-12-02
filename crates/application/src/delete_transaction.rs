use std::sync::Arc;

use shared::{AssetId, TransactionId};
use transaction::TransactionProvider;

use crate::UseCaseError;

pub struct DeleteTransaction {
    pub transaction_provider: Arc<dyn TransactionProvider>,
}

pub struct Command {
    /// Le compte dont la page envoie la demande : une transaction désignée depuis un autre compte
    /// (lien périmé ou forgé) est traitée comme absente.
    pub asset_id: AssetId,
    pub transaction_id: TransactionId,
}

pub struct Output {
    /// Le libellé de l'opération retirée, pour la confirmation.
    pub label: String,
}

impl DeleteTransaction {
    /// Retire une opération du compte (un doublon, par exemple). Elle disparaît du budget, des
    /// prévisions et du projet auquel elle était rattachée ; le solde du compte, lui, ne change pas.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let transaction = self
            .transaction_provider
            .read(&command.transaction_id)
            .await?
            .filter(|t| t.asset_id == command.asset_id)
            .ok_or_else(|| {
                UseCaseError::refusal(
                    "Cette opération n'existe plus : elle a peut-être déjà été supprimée.",
                )
            })?;
        self.transaction_provider.delete(&transaction.id).await?;
        Ok(Output {
            label: transaction.label,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use rust_decimal::Decimal;
    use shared::{Currency, Money};
    use testing::InMemoryTransactions;
    use transaction::{Transaction, TransactionSource};

    fn transaction(asset: &str, label: &str) -> Transaction {
        Transaction {
            id: TransactionId::generate(),
            asset_id: asset.into(),
            booked_on: NaiveDate::from_ymd_opt(2026, 11, 9).unwrap(),
            amount: Money::new(Decimal::ONE, Currency::Eur),
            label: label.into(),
            source: TransactionSource::Csv,
            category_id: None,
        }
    }

    #[tokio::test]
    async fn supprime_une_seule_operation_du_compte() {
        let (kept, removed) = (transaction("a", "garde"), transaction("a", "doublon"));
        let store = Arc::new(InMemoryTransactions::with([kept.clone(), removed.clone()]));
        let use_case = DeleteTransaction {
            transaction_provider: store.clone(),
        };
        let output = use_case
            .handle(Command {
                asset_id: "a".into(),
                transaction_id: removed.id,
            })
            .await
            .unwrap();
        assert_eq!(output.label, "doublon");
        assert_eq!(store.read_of_asset(&"a".into()).await.unwrap(), vec![kept]);
    }

    #[tokio::test]
    async fn refuse_une_operation_d_un_autre_compte_ou_inconnue() {
        let other = transaction("b", "autre");
        let store = Arc::new(InMemoryTransactions::with([other.clone()]));
        let use_case = DeleteTransaction {
            transaction_provider: store.clone(),
        };
        for id in [other.id.clone(), TransactionId::generate()] {
            let result = use_case
                .handle(Command {
                    asset_id: "a".into(),
                    transaction_id: id,
                })
                .await;
            assert!(matches!(result, Err(UseCaseError::Refusal(_))));
        }
        assert_eq!(store.read_of_asset(&"b".into()).await.unwrap(), vec![other]);
    }
}
