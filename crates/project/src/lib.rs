//! Les projets financiers : un gain ou une dépense à une échéance, que l'on veut pouvoir comparer
//! aux autres (ordre de priorité) et confronter au prévisionnel (faisabilité, calculée ailleurs).

use async_trait::async_trait;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use shared::{Money, ProjectId, TransactionId};

/// Où en est le projet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectStatus {
    /// Une envie : évaluée, mais jamais comptée dans le prévisionnel.
    Idea,
    /// Décidé : compté dans le prévisionnel.
    Planned,
    /// Fait : l'opération est dans les relevés, le projet n'est plus compté.
    Done,
    /// Renoncé : n'est plus compté ni évalué.
    Abandoned,
}

impl ProjectStatus {
    pub const ALL: [ProjectStatus; 4] = [Self::Idea, Self::Planned, Self::Done, Self::Abandoned];

    pub fn code(self) -> &'static str {
        match self {
            Self::Idea => "idea",
            Self::Planned => "planned",
            Self::Done => "done",
            Self::Abandoned => "abandoned",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.code() == code)
    }

    /// Le projet pèse-t-il encore sur l'avenir (ni fait, ni abandonné) ?
    pub fn is_open(self) -> bool {
        matches!(self, Self::Idea | Self::Planned)
    }
}

/// À quel point on est sûr que le projet aura lieu (pour une dépense) ou rapportera (pour un gain).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Certainty {
    Certain,
    Probable,
    Uncertain,
}

impl Certainty {
    pub const ALL: [Certainty; 3] = [Self::Certain, Self::Probable, Self::Uncertain];

    pub fn code(self) -> &'static str {
        match self {
            Self::Certain => "certain",
            Self::Probable => "probable",
            Self::Uncertain => "uncertain",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.code() == code)
    }
}

/// Un projet. Le montant est signé : négatif pour une dépense, positif pour un gain. La priorité est un rang :
/// 1 est le projet le plus prioritaire, deux projets n'ont jamais le même rang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub label: String,
    pub amount: Money,
    pub due_on: NaiveDate,
    pub rank: u32,
    pub status: ProjectStatus,
    pub certainty: Certainty,
}

impl Project {
    pub fn is_expense(&self) -> bool {
        self.amount.amount < Decimal::ZERO
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.label.trim().is_empty() {
            return Err("Le projet a besoin d'un nom.".to_owned());
        }
        if self.amount.amount.is_zero() {
            return Err(
                "Le montant d'un projet ne peut pas être nul : une dépense ou un gain.".to_owned(),
            );
        }
        Ok(())
    }
}

#[async_trait]
pub trait ProjectProvider: Send + Sync {
    /// Tous les projets, du plus prioritaire au moins prioritaire.
    async fn read_all(&self) -> anyhow::Result<Vec<Project>>;
    async fn read(&self, id: &ProjectId) -> anyhow::Result<Option<Project>>;
    /// Ajoute ou met à jour (par identifiant).
    async fn write(&self, project: &Project) -> anyhow::Result<()>;
    /// Supprime le projet et ses rattachements (les opérations, elles, restent).
    async fn delete(&self, id: &ProjectId) -> anyhow::Result<()>;
    /// Réécrit les rangs : le premier identifiant reçoit le rang 1, et ainsi de suite.
    async fn write_order(&self, ids: &[ProjectId]) -> anyhow::Result<()>;
    /// Les opérations rattachées à un projet, chacune au plus à un projet : `(projet, opération)`.
    async fn read_links(&self) -> anyhow::Result<Vec<(ProjectId, TransactionId)>>;
    /// Rattache des opérations à un projet.
    async fn link(&self, id: &ProjectId, transactions: &[TransactionId]) -> anyhow::Result<()>;
    /// Détache une opération de son projet.
    async fn unlink(&self, transaction: &TransactionId) -> anyhow::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::Currency;

    fn project(amount: i64) -> Project {
        Project {
            id: ProjectId::generate(),
            label: "Voyage".into(),
            amount: Money::new(Decimal::from(amount), Currency::Eur),
            due_on: NaiveDate::from_ymd_opt(2027, 7, 1).unwrap(),
            rank: 1,
            status: ProjectStatus::Planned,
            certainty: Certainty::Certain,
        }
    }

    #[test]
    fn un_projet_a_un_nom_et_un_montant() {
        assert!(project(-2_000).validate().is_ok());
        assert!(project(0).validate().is_err());
        let mut nameless = project(-1);
        nameless.label = "  ".into();
        assert!(nameless.validate().is_err());
    }

    #[test]
    fn le_signe_distingue_depense_et_gain() {
        assert!(project(-10).is_expense());
        assert!(!project(10).is_expense());
    }

    #[test]
    fn les_codes_se_relisent() {
        for s in ProjectStatus::ALL {
            assert_eq!(ProjectStatus::from_code(s.code()), Some(s));
        }
        for c in Certainty::ALL {
            assert_eq!(Certainty::from_code(c.code()), Some(c));
        }
        assert!(ProjectStatus::Idea.is_open() && !ProjectStatus::Done.is_open());
    }
}
