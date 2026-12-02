use std::sync::Arc;

use project::ProjectProvider;
use shared::TransactionId;

use crate::UseCaseError;

pub struct UnlinkProjectTransaction {
    pub project_provider: Arc<dyn ProjectProvider>,
}

pub struct Command {
    pub transaction_id: TransactionId,
}

pub struct Output {
    /// Le nom du projet que l'opération a quitté.
    pub label: String,
}

impl UnlinkProjectTransaction {
    /// Détache une opération de son projet : la jauge baisse, et la part redevient à compter dans les prévisions.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let links = self.project_provider.read_links().await?;
        let (project_id, _) = links
            .into_iter()
            .find(|(_, t)| t == &command.transaction_id)
            .ok_or_else(|| {
                UseCaseError::refusal("Cette opération n'est rattachée à aucun projet.")
            })?;
        let label = self
            .project_provider
            .read(&project_id)
            .await?
            .map_or_else(String::new, |p| p.label);
        self.project_provider
            .unlink(&command.transaction_id)
            .await?;
        Ok(Output { label })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use project::{Certainty, Project, ProjectStatus};
    use rust_decimal::Decimal;
    use shared::{Currency, Money};
    use testing::InMemoryProjects;

    #[tokio::test]
    async fn detache_une_operation_et_refuse_celle_qui_n_est_pas_rattachee() {
        let voyage = Project {
            id: "Voyage".into(),
            label: "Voyage".into(),
            amount: Money::new(Decimal::from(-100), Currency::Eur),
            due_on: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            rank: 1,
            status: ProjectStatus::Planned,
            certainty: Certainty::Certain,
        };
        let store = Arc::new(InMemoryProjects::with_links(
            [voyage],
            [("Voyage".into(), "billets".into())],
        ));
        let unlink = UnlinkProjectTransaction {
            project_provider: store.clone(),
        };
        let output = unlink
            .handle(Command {
                transaction_id: "billets".into(),
            })
            .await
            .unwrap();
        assert_eq!(output.label, "Voyage");
        assert!(store.read_links().await.unwrap().is_empty());
        let again = unlink
            .handle(Command {
                transaction_id: "billets".into(),
            })
            .await;
        assert!(matches!(again, Err(UseCaseError::Refusal(_))));
    }
}
