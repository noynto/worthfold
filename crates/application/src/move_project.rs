use std::sync::Arc;

use project::ProjectProvider;
use shared::ProjectId;

use crate::{NOT_FOUND, UseCaseError};

pub struct MoveProject {
    pub project_provider: Arc<dyn ProjectProvider>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Vers plus de priorité (rang plus petit).
    Up,
    Down,
}

pub struct Command {
    pub id: ProjectId,
    pub direction: Direction,
}

pub struct Output {
    pub label: String,
}

impl MoveProject {
    /// Échange le projet avec son voisin dans l'ordre de priorité. Au bout de la liste, il ne se passe rien.
    pub async fn handle(&self, command: Command) -> Result<Output, UseCaseError> {
        let mut ids: Vec<ProjectId> = self
            .project_provider
            .read_all()
            .await?
            .into_iter()
            .map(|p| p.id)
            .collect();
        let position = ids
            .iter()
            .position(|id| id == &command.id)
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        let target = match command.direction {
            Direction::Up => position.checked_sub(1),
            Direction::Down => Some(position + 1).filter(|n| *n < ids.len()),
        };
        if let Some(target) = target {
            ids.swap(position, target);
            self.project_provider.write_order(&ids).await?;
        }
        let project = self
            .project_provider
            .read(&command.id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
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

    async fn order(store: &InMemoryProjects) -> Vec<String> {
        store
            .read_all()
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.label)
            .collect()
    }

    #[tokio::test]
    async fn monte_et_descend_d_un_rang_et_s_arrete_aux_bouts() {
        let store = Arc::new(InMemoryProjects::with([
            project("a", 1),
            project("b", 2),
            project("c", 3),
        ]));
        let mover = MoveProject {
            project_provider: store.clone(),
        };
        let go = |id: &str, direction| Command {
            id: id.into(),
            direction,
        };
        mover.handle(go("c", Direction::Up)).await.unwrap();
        assert_eq!(order(&store).await, ["a", "c", "b"]);
        mover.handle(go("a", Direction::Down)).await.unwrap();
        assert_eq!(order(&store).await, ["c", "a", "b"]);
        // Au bout de la liste : rien ne bouge.
        mover.handle(go("c", Direction::Up)).await.unwrap();
        mover.handle(go("b", Direction::Down)).await.unwrap();
        assert_eq!(order(&store).await, ["c", "a", "b"]);
        assert!(matches!(
            mover.handle(go("x", Direction::Up)).await,
            Err(UseCaseError::Refusal(_))
        ));
    }
}
