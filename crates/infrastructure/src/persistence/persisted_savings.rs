use anyhow::Context;
use async_trait::async_trait;
use rust_decimal::Decimal;
use savings::{Savings, SavingsProvider};
use shared::AssetId;
use sqlx::{FromRow, PgPool};

pub struct PersistedSavings {
    pool: PgPool,
}

impl PersistedSavings {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct SavingsRow {
    asset_id: String,
    annual_rate: Decimal,
    monthly_deposit: Decimal,
    deposit_day: i32,
    ceiling: Option<Decimal>,
    source_account_id: Option<String>,
    pattern: Option<String>,
}

impl TryFrom<SavingsRow> for Savings {
    type Error = anyhow::Error;

    fn try_from(row: SavingsRow) -> anyhow::Result<Self> {
        Ok(Savings {
            asset_id: AssetId::from(row.asset_id),
            annual_rate: row.annual_rate,
            monthly_deposit: row.monthly_deposit,
            deposit_day: u32::try_from(row.deposit_day)
                .context("Jour de versement invalide en base.")?,
            ceiling: row.ceiling,
            source_account_id: row.source_account_id.map(AssetId::from),
            pattern: row.pattern,
        })
    }
}

const COLUMNS: &str =
    "asset_id, annual_rate, monthly_deposit, deposit_day, ceiling, source_account_id, pattern";

#[async_trait]
impl SavingsProvider for PersistedSavings {
    async fn read_all(&self) -> anyhow::Result<Vec<Savings>> {
        sqlx::query_as::<_, SavingsRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM savings ORDER BY asset_id"
        )))
        .fetch_all(&self.pool)
        .await
        .context("Impossible de lire les conditions des livrets.")?
        .into_iter()
        .map(Savings::try_from)
        .collect()
    }

    async fn read(&self, asset_id: &AssetId) -> anyhow::Result<Option<Savings>> {
        sqlx::query_as::<_, SavingsRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM savings WHERE asset_id = $1"
        )))
        .bind(asset_id.as_str())
        .fetch_optional(&self.pool)
        .await
        .with_context(|| format!("Impossible de lire les conditions du livret {asset_id}."))?
        .map(Savings::try_from)
        .transpose()
    }

    async fn write(&self, savings: &Savings) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO savings (asset_id, annual_rate, monthly_deposit, deposit_day, ceiling, source_account_id, pattern)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (asset_id) DO UPDATE SET
                 annual_rate = EXCLUDED.annual_rate, monthly_deposit = EXCLUDED.monthly_deposit,
                 deposit_day = EXCLUDED.deposit_day, ceiling = EXCLUDED.ceiling,
                 source_account_id = EXCLUDED.source_account_id, pattern = EXCLUDED.pattern",
        )
        .bind(savings.asset_id.as_str())
        .bind(savings.annual_rate)
        .bind(savings.monthly_deposit)
        .bind(i32::try_from(savings.deposit_day).context("Jour de versement trop grand.")?)
        .bind(savings.ceiling)
        .bind(savings.source_account_id.as_ref().map(AssetId::as_str))
        .bind(savings.pattern.as_deref())
        .execute(&self.pool)
        .await
        .with_context(|| {
            format!(
                "Impossible d'écrire les conditions du livret {}.",
                savings.asset_id
            )
        })?;
        Ok(())
    }

    async fn delete(&self, asset_id: &AssetId) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM savings WHERE asset_id = $1")
            .bind(asset_id.as_str())
            .execute(&self.pool)
            .await
            .with_context(|| {
                format!("Impossible de supprimer les conditions du livret {asset_id}.")
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::testdb;
    use asset::{Asset, AssetKind, AssetProvider};
    use shared::Currency;

    #[tokio::test]
    async fn ecrit_relit_remplace_et_supprime_les_conditions() {
        let Some(db) = testdb::database().await else {
            return;
        };
        let assets = crate::persistence::PersistedAssets::new(db.pool.clone());
        for (id, kind) in [
            ("livret", AssetKind::SavingsBook),
            ("compte", AssetKind::BankAccount),
        ] {
            assets
                .write(&Asset {
                    id: id.into(),
                    name: id.into(),
                    kind,
                    currency: Currency::Eur,
                    bank_name: None,
                    account_number: None,
                })
                .await
                .unwrap();
        }
        let store = PersistedSavings::new(db.pool.clone());
        let mut terms = Savings {
            asset_id: "livret".into(),
            annual_rate: "1.5".parse().unwrap(),
            monthly_deposit: Decimal::from(200),
            deposit_day: 5,
            ceiling: Some(Decimal::from(22_950)),
            source_account_id: Some("compte".into()),
            pattern: Some("livret a".into()),
        };
        store.write(&terms).await.unwrap();
        assert_eq!(
            store.read(&"livret".into()).await.unwrap(),
            Some(terms.clone())
        );

        terms.monthly_deposit = Decimal::ZERO;
        terms.ceiling = None;
        terms.source_account_id = None;
        terms.pattern = None;
        store.write(&terms).await.unwrap();
        assert_eq!(store.read_all().await.unwrap(), vec![terms]);

        store.delete(&"livret".into()).await.unwrap();
        assert_eq!(store.read(&"livret".into()).await.unwrap(), None);
        db.drop_db().await;
    }
}
