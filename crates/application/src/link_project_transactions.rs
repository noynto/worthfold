use std::sync::Arc;

use project::ProjectProvider;
use rust_decimal::Decimal;
use shared::{ProjectId, TransactionId};
use transaction::TransactionProvider;

use crate::{NOT_FOUND, UseCaseError};

pub struct LinkProjectTransactions {
    pub project_provider: Arc<dyn ProjectProvider>,
    pub transaction_provider: Arc<dyn TransactionProvider>,
}

pub struct Command {
    pub project_id: ProjectId,
    pub transaction_ids: Vec<TransactionId>,
}

pub struct Output {
    pub label: String,
    pub linked: usize,
}

impl LinkProjectTransactions {
    /// Rattache des opérations à un projet : la part qu'elles représentent est déjà faite (la jauge), donc déjà
    /// dans le solde. Une opération ne sert qu'un projet, du même sens que lui (une dépense à une dépense, une entrée
    /// à un gain), dans la même devise.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let project = self
            .project_provider
            .read(&command.project_id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        if command.transaction_ids.is_empty() {
            return Err(UseCaseError::refusal(
                "Coche au moins une opération à rattacher.",
            ));
        }
        let links = self.project_provider.read_links().await?;
        let mut seen = Vec::new();
        for id in &command.transaction_ids {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let transaction = self
                .transaction_provider
                .read(id)
                .await?
                .ok_or_else(|| UseCaseError::refusal("Cette opération n'existe plus."))?;
            if links.iter().any(|(p, t)| t == id && p != &project.id) {
                return Err(UseCaseError::refusal(format!(
                    "« {} » est déjà rattachée à un autre projet : détache-la d'abord.",
                    transaction.label
                )));
            }
            if transaction.amount.currency != project.amount.currency {
                return Err(UseCaseError::refusal(format!(
                    "« {} » n'est pas dans la devise du projet.",
                    transaction.label
                )));
            }
            if (transaction.amount.amount < Decimal::ZERO) != project.is_expense() {
                return Err(UseCaseError::refusal(format!(
                    "« {} » ne va pas dans le sens du projet : {}.",
                    transaction.label,
                    if project.is_expense() {
                        "une dépense se rattache à une dépense"
                    } else {
                        "un gain se rattache à une entrée d'argent"
                    }
                )));
            }
        }
        let ids: Vec<TransactionId> = seen.into_iter().cloned().collect();
        self.project_provider.link(&project.id, &ids).await?;
        Ok(Output {
            label: project.label,
            linked: ids.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use project::{Certainty, Project, ProjectStatus};
    use shared::{Currency, Money};
    use testing::{InMemoryProjects, InMemoryTransactions};
    use transaction::{Transaction, TransactionSource};

    fn project(label: &str, amount: i64) -> Project {
        Project {
            id: label.into(),
            label: label.into(),
            amount: Money::new(Decimal::from(amount), Currency::Eur),
            due_on: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            rank: 1,
            status: ProjectStatus::Planned,
            certainty: Certainty::Certain,
        }
    }

    fn transaction(id: &str, amount: i64) -> Transaction {
        Transaction {
            id: id.into(),
            asset_id: "compte".into(),
            booked_on: NaiveDate::from_ymd_opt(2026, 11, 3).unwrap(),
            amount: Money::new(Decimal::from(amount), Currency::Eur),
            label: id.into(),
            source: TransactionSource::Csv,
            category_id: None,
        }
    }

    fn setup() -> (LinkProjectTransactions, Arc<InMemoryProjects>) {
        let projects = Arc::new(InMemoryProjects::with([
            project("Voyage", -2_000),
            project("Prime", 500),
            project("Travaux", -9_000),
        ]));
        (
            LinkProjectTransactions {
                project_provider: projects.clone(),
                transaction_provider: Arc::new(InMemoryTransactions::with([
                    transaction("billets", -300),
                    transaction("hotel", -200),
                    transaction("virement", 500),
                ])),
            },
            projects,
        )
    }

    fn command(project: &str, transactions: &[&str]) -> Command {
        Command {
            project_id: project.into(),
            transaction_ids: transactions.iter().map(|t| (*t).into()).collect(),
        }
    }

    #[tokio::test]
    async fn rattache_plusieurs_operations_une_seule_fois() {
        let (link, projects) = setup();
        let output = link
            .handle(command("Voyage", &["billets", "hotel", "billets"]))
            .await
            .unwrap();
        assert_eq!(output.linked, 2);
        assert_eq!(projects.read_links().await.unwrap().len(), 2);
        // Rattacher de nouveau au même projet ne change rien.
        link.handle(command("Voyage", &["hotel"])).await.unwrap();
        assert_eq!(projects.read_links().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn refuse_une_operation_deja_prise_de_l_autre_sens_ou_inconnue() {
        let (link, projects) = setup();
        link.handle(command("Voyage", &["billets"])).await.unwrap();
        for (project, transactions) in [
            ("Travaux", vec!["billets"]),
            ("Voyage", vec!["virement"]),
            ("Prime", vec!["hotel"]),
            ("Voyage", vec!["absente"]),
            ("Voyage", vec![]),
            ("Inconnu", vec!["hotel"]),
        ] {
            let result = link.handle(command(project, &transactions)).await;
            assert!(
                matches!(result, Err(UseCaseError::Refusal(_))),
                "{project} {transactions:?}"
            );
        }
        // Rien n'a été rattaché par les refus.
        assert_eq!(projects.read_links().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn un_gain_se_rattache_a_une_entree() {
        let (link, projects) = setup();
        link.handle(command("Prime", &["virement"])).await.unwrap();
        assert_eq!(projects.read_links().await.unwrap().len(), 1);
    }
}
