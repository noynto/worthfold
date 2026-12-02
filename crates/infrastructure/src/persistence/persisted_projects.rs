use anyhow::Context;
use async_trait::async_trait;
use chrono::NaiveDate;
use project::{Certainty, Project, ProjectProvider, ProjectStatus};
use rust_decimal::Decimal;
use shared::{Currency, Money, ProjectId, TransactionId};
use sqlx::{FromRow, PgPool};

pub struct PersistedProjects {
    pool: PgPool,
}

impl PersistedProjects {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct ProjectRow {
    id: String,
    label: String,
    amount: Decimal,
    currency: String,
    due_on: NaiveDate,
    rank: i32,
    status: String,
    certainty: String,
}

impl TryFrom<ProjectRow> for Project {
    type Error = anyhow::Error;

    fn try_from(row: ProjectRow) -> anyhow::Result<Self> {
        Ok(Project {
            id: ProjectId::from(row.id),
            label: row.label,
            amount: Money::new(
                row.amount,
                row.currency
                    .parse::<Currency>()
                    .context("Devise de projet invalide en base.")?,
            ),
            due_on: row.due_on,
            rank: u32::try_from(row.rank).context("Rang de projet invalide en base.")?,
            status: ProjectStatus::from_code(&row.status)
                .with_context(|| format!("Statut de projet inconnu en base : {}.", row.status))?,
            certainty: Certainty::from_code(&row.certainty).with_context(|| {
                format!("Certitude de projet inconnue en base : {}.", row.certainty)
            })?,
        })
    }
}

const COLUMNS: &str = "id, label, amount, currency, due_on, rank, status, certainty";

#[async_trait]
impl ProjectProvider for PersistedProjects {
    async fn read_all(&self) -> anyhow::Result<Vec<Project>> {
        sqlx::query_as::<_, ProjectRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM projects ORDER BY rank, id"
        )))
        .fetch_all(&self.pool)
        .await
        .context("Impossible de lire les projets.")?
        .into_iter()
        .map(Project::try_from)
        .collect()
    }

    async fn read(&self, id: &ProjectId) -> anyhow::Result<Option<Project>> {
        sqlx::query_as::<_, ProjectRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM projects WHERE id = $1"
        )))
        .bind(id.as_str())
        .fetch_optional(&self.pool)
        .await
        .with_context(|| format!("Impossible de lire le projet {id}."))?
        .map(Project::try_from)
        .transpose()
    }

    async fn write(&self, project: &Project) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO projects (id, label, amount, currency, due_on, rank, status, certainty)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (id) DO UPDATE SET
                 label = EXCLUDED.label, amount = EXCLUDED.amount, currency = EXCLUDED.currency,
                 due_on = EXCLUDED.due_on, rank = EXCLUDED.rank, status = EXCLUDED.status,
                 certainty = EXCLUDED.certainty",
        )
        .bind(project.id.as_str())
        .bind(&project.label)
        .bind(project.amount.amount)
        .bind(project.amount.currency.code())
        .bind(project.due_on)
        .bind(i32::try_from(project.rank).context("Rang de projet trop grand.")?)
        .bind(project.status.code())
        .bind(project.certainty.code())
        .execute(&self.pool)
        .await
        .with_context(|| format!("Impossible d'écrire le projet {}.", project.id))?;
        Ok(())
    }

    async fn delete(&self, id: &ProjectId) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM projects WHERE id = $1")
            .bind(id.as_str())
            .execute(&self.pool)
            .await
            .with_context(|| format!("Impossible de supprimer le projet {id}."))?;
        Ok(())
    }

    async fn read_links(&self) -> anyhow::Result<Vec<(ProjectId, TransactionId)>> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT project_id, transaction_id FROM project_transactions ORDER BY project_id, transaction_id",
        )
        .fetch_all(&self.pool)
        .await
        .context("Impossible de lire les opérations rattachées aux projets.")?;
        Ok(rows
            .into_iter()
            .map(|(project, transaction)| {
                (ProjectId::from(project), TransactionId::from(transaction))
            })
            .collect())
    }

    async fn link(&self, id: &ProjectId, transactions: &[TransactionId]) -> anyhow::Result<()> {
        let mut transaction = self.pool.begin().await?;
        for linked in transactions {
            sqlx::query(
                "INSERT INTO project_transactions (transaction_id, project_id) VALUES ($1, $2)
                 ON CONFLICT (transaction_id) DO UPDATE SET project_id = EXCLUDED.project_id",
            )
            .bind(linked.as_str())
            .bind(id.as_str())
            .execute(&mut *transaction)
            .await
            .with_context(|| {
                format!("Impossible de rattacher l'opération {linked} au projet {id}.")
            })?;
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn unlink(&self, transaction: &TransactionId) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM project_transactions WHERE transaction_id = $1")
            .bind(transaction.as_str())
            .execute(&self.pool)
            .await
            .with_context(|| format!("Impossible de détacher l'opération {transaction}."))?;
        Ok(())
    }

    async fn write_order(&self, ids: &[ProjectId]) -> anyhow::Result<()> {
        let mut transaction = self.pool.begin().await?;
        for (index, id) in ids.iter().enumerate() {
            let rank = i32::try_from(index + 1).context("Trop de projets.")?;
            sqlx::query("UPDATE projects SET rank = $1 WHERE id = $2")
                .bind(rank)
                .bind(id.as_str())
                .execute(&mut *transaction)
                .await
                .context("Impossible de classer les projets.")?;
        }
        transaction.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::testdb;
    use asset::AssetProvider;
    use transaction::TransactionProvider;

    fn project(label: &str, rank: u32, amount: i64) -> Project {
        Project {
            id: ProjectId::generate(),
            label: label.into(),
            amount: Money::new(Decimal::from(amount), Currency::Eur),
            due_on: NaiveDate::from_ymd_opt(2027, 7, 1).unwrap(),
            rank,
            status: ProjectStatus::Planned,
            certainty: Certainty::Probable,
        }
    }

    #[tokio::test]
    async fn ecrit_relit_classe_et_supprime_les_projets() {
        let Some(db) = testdb::database().await else {
            return;
        };
        let store = PersistedProjects::new(db.pool.clone());
        let voyage = project("Voyage", 1, -3_000);
        let prime = project("Prime", 2, 1_500);
        store.write(&voyage).await.unwrap();
        store.write(&prime).await.unwrap();
        assert_eq!(
            store.read_all().await.unwrap(),
            vec![voyage.clone(), prime.clone()]
        );

        store
            .write_order(&[prime.id.clone(), voyage.id.clone()])
            .await
            .unwrap();
        let ordered = store.read_all().await.unwrap();
        assert_eq!(
            ordered
                .iter()
                .map(|p| (p.label.as_str(), p.rank))
                .collect::<Vec<_>>(),
            vec![("Prime", 1), ("Voyage", 2)]
        );

        let mut renamed = voyage.clone();
        renamed.status = ProjectStatus::Done;
        store.write(&renamed).await.unwrap();
        assert_eq!(
            store.read(&voyage.id).await.unwrap().unwrap().status,
            ProjectStatus::Done
        );

        // Rattacher des opérations, les relire, en détacher une ; supprimer le projet défait le reste.
        let assets = crate::persistence::PersistedAssets::new(db.pool.clone());
        assets
            .write(&asset::Asset {
                id: "compte".into(),
                name: "Compte".into(),
                kind: asset::AssetKind::BankAccount,
                currency: Currency::Eur,
                bank_name: None,
                account_number: None,
            })
            .await
            .unwrap();
        let transactions = crate::persistence::PersistedTransactions::new(db.pool.clone());
        let transaction = |id: &str| transaction::Transaction {
            id: id.into(),
            asset_id: "compte".into(),
            booked_on: NaiveDate::from_ymd_opt(2027, 7, 2).unwrap(),
            amount: Money::new(Decimal::from(-100), Currency::Eur),
            label: "CB".into(),
            source: transaction::TransactionSource::Csv,
            category_id: None,
        };
        transactions
            .write_many(&[transaction("t1"), transaction("t2")])
            .await
            .unwrap();
        store
            .link(&voyage.id, &["t1".into(), "t2".into()])
            .await
            .unwrap();
        assert_eq!(store.read_links().await.unwrap().len(), 2);
        store.unlink(&"t1".into()).await.unwrap();
        assert_eq!(
            store.read_links().await.unwrap(),
            vec![(voyage.id.clone(), TransactionId::from("t2"))]
        );

        store.delete(&voyage.id).await.unwrap();
        assert_eq!(store.read(&voyage.id).await.unwrap(), None);
        assert!(store.read_links().await.unwrap().is_empty());
        db.drop_db().await;
    }
}
