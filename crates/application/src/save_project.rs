use std::sync::Arc;

use chrono::NaiveDate;
use project::{Certainty, Project, ProjectProvider, ProjectStatus};
use rust_decimal::Decimal;
use shared::{Currency, Money, ProjectId};

use crate::{NOT_FOUND, UseCaseError};

pub struct SaveProject {
    pub project_provider: Arc<dyn ProjectProvider>,
}

pub struct Command {
    /// Absent pour un nouveau projet ; présent pour modifier un projet existant (son rang ne change pas).
    pub id: Option<ProjectId>,
    pub label: String,
    /// Signé : négatif pour une dépense, positif pour un gain.
    pub amount: Decimal,
    pub currency: Currency,
    pub due_on: NaiveDate,
    pub status: ProjectStatus,
    pub certainty: Certainty,
}

pub struct Output {
    pub project: Project,
    pub created: bool,
}

impl SaveProject {
    /// Ajoute un projet en dernier dans l'ordre de priorité, ou modifie un projet existant.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let existing = match &command.id {
            Some(id) => Some(
                self.project_provider
                    .read(id)
                    .await?
                    .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?,
            ),
            None => None,
        };
        let rank = match &existing {
            Some(project) => project.rank,
            None => {
                self.project_provider
                    .read_all()
                    .await?
                    .iter()
                    .map(|p| p.rank)
                    .max()
                    .unwrap_or(0)
                    + 1
            }
        };
        let project = Project {
            id: command.id.unwrap_or_else(ProjectId::generate),
            label: command.label.trim().to_owned(),
            amount: Money::new(command.amount, command.currency),
            due_on: command.due_on,
            rank,
            status: command.status,
            certainty: command.certainty,
        };
        project.validate().map_err(UseCaseError::refusal)?;
        self.project_provider.write(&project).await?;
        Ok(Output {
            project,
            created: existing.is_none(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use testing::InMemoryProjects;

    fn command(label: &str, amount: i64) -> Command {
        Command {
            id: None,
            label: label.into(),
            amount: Decimal::from(amount),
            currency: Currency::Eur,
            due_on: NaiveDate::from_ymd_opt(2027, 6, 1).unwrap(),
            status: ProjectStatus::Planned,
            certainty: Certainty::Certain,
        }
    }

    fn use_case() -> (SaveProject, Arc<InMemoryProjects>) {
        let store = Arc::new(InMemoryProjects::default());
        (
            SaveProject {
                project_provider: store.clone(),
            },
            store,
        )
    }

    #[tokio::test]
    async fn un_nouveau_projet_passe_en_dernier() {
        let (save, store) = use_case();
        let first = save.handle(command("Voyage", -2_000)).await.unwrap();
        let second = save.handle(command("Prime", 1_500)).await.unwrap();
        assert!(first.created && second.created);
        assert_eq!((first.project.rank, second.project.rank), (1, 2));
        assert_eq!(store.read_all().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn modifier_un_projet_garde_son_rang() {
        let (save, store) = use_case();
        let first = save.handle(command("Voyage", -2_000)).await.unwrap();
        save.handle(command("Prime", 1_500)).await.unwrap();
        let mut edit = command("  Grand voyage ", -2_500);
        edit.id = Some(first.project.id.clone());
        let edited = save.handle(edit).await.unwrap();
        assert!(!edited.created);
        let stored = store.read(&first.project.id).await.unwrap().unwrap();
        assert_eq!(
            (stored.label.as_str(), stored.rank, stored.amount.amount),
            ("Grand voyage", 1, Decimal::from(-2_500))
        );
        assert_eq!(store.read_all().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn refuse_un_projet_sans_nom_sans_montant_ou_inconnu() {
        let (save, _) = use_case();
        assert!(matches!(
            save.handle(command(" ", -10)).await,
            Err(UseCaseError::Refusal(_))
        ));
        assert!(matches!(
            save.handle(command("Voyage", 0)).await,
            Err(UseCaseError::Refusal(_))
        ));
        let mut unknown = command("Voyage", -10);
        unknown.id = Some("absent".into());
        assert!(matches!(
            save.handle(unknown).await,
            Err(UseCaseError::Refusal(_))
        ));
    }
}
