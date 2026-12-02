use std::sync::Arc;

use project::ProjectProvider;
use shared::ProjectId;

use crate::{NOT_FOUND, UseCaseError};

pub struct DeleteProject {
    pub project_provider: Arc<dyn ProjectProvider>,
}

pub struct Command {
    pub id: ProjectId,
}

pub struct Output {
    pub label: String,
}

impl DeleteProject {
    /// Supprime un projet ; les suivants remontent d'un rang.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let project = self
            .project_provider
            .read(&command.id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        self.project_provider.delete(&project.id).await?;
        let remaining: Vec<ProjectId> = self
            .project_provider
            .read_all()
            .await?
            .into_iter()
            .map(|p| p.id)
            .collect();
        self.project_provider.write_order(&remaining).await?;
        Ok(Output {
            label: project.label,
        })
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

    fn project(label: &str, rank: u32) -> Project {
        Project {
            id: label.into(),
            label: label.into(),
            amount: Money::new(Decimal::from(-100), Currency::Eur),
            due_on: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            rank,
            status: ProjectStatus::Planned,
            certainty: Certainty::Certain,
        }
    }

    #[tokio::test]
    async fn supprime_et_referme_l_ordre() {
        let store = Arc::new(InMemoryProjects::with([
            project("a", 1),
            project("b", 2),
            project("c", 3),
        ]));
        let output = DeleteProject {
            project_provider: store.clone(),
        }
        .handle(Command { id: "b".into() })
        .await
        .unwrap();
        assert_eq!(output.label, "b");
        let left: Vec<_> = store
            .read_all()
            .await
            .unwrap()
            .into_iter()
            .map(|p| (p.label, p.rank))
            .collect();
        assert_eq!(left, vec![("a".into(), 1), ("c".into(), 2)]);
    }

    #[tokio::test]
    async fn refuse_un_projet_inconnu() {
        let result = DeleteProject {
            project_provider: Arc::new(InMemoryProjects::default()),
        }
        .handle(Command { id: "x".into() })
        .await;
        assert!(matches!(result, Err(UseCaseError::Refusal(_))));
    }
}
