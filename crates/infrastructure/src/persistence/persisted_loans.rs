use anyhow::Context;
use async_trait::async_trait;
use chrono::NaiveDate;
use loan::{Loan, LoanProvider};
use rust_decimal::Decimal;
use shared::AssetId;
use sqlx::{FromRow, PgPool};

pub struct PersistedLoans {
    pool: PgPool,
}

impl PersistedLoans {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct LoanRow {
    asset_id: String,
    principal: Decimal,
    annual_rate: Decimal,
    months: i32,
    first_payment_on: NaiveDate,
    insurance: Decimal,
    debit_account_id: Option<String>,
    pattern: Option<String>,
}

impl TryFrom<LoanRow> for Loan {
    type Error = anyhow::Error;

    fn try_from(row: LoanRow) -> anyhow::Result<Self> {
        Ok(Loan {
            asset_id: AssetId::from(row.asset_id),
            principal: row.principal,
            annual_rate: row.annual_rate,
            months: u32::try_from(row.months).context("Durée de prêt invalide en base.")?,
            first_payment_on: row.first_payment_on,
            insurance: row.insurance,
            debit_account_id: row.debit_account_id.map(AssetId::from),
            pattern: row.pattern,
        })
    }
}

const COLUMNS: &str = "asset_id, principal, annual_rate, months, first_payment_on, insurance, debit_account_id, pattern";

#[async_trait]
impl LoanProvider for PersistedLoans {
    async fn read_all(&self) -> anyhow::Result<Vec<Loan>> {
        sqlx::query_as::<_, LoanRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM loans ORDER BY asset_id"
        )))
        .fetch_all(&self.pool)
        .await
        .context("Impossible de lire les prêts.")?
        .into_iter()
        .map(Loan::try_from)
        .collect()
    }

    async fn read(&self, asset_id: &AssetId) -> anyhow::Result<Option<Loan>> {
        sqlx::query_as::<_, LoanRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM loans WHERE asset_id = $1"
        )))
        .bind(asset_id.as_str())
        .fetch_optional(&self.pool)
        .await
        .with_context(|| format!("Impossible de lire le prêt {asset_id}."))?
        .map(Loan::try_from)
        .transpose()
    }

    async fn write(&self, loan: &Loan) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO loans (asset_id, principal, annual_rate, months, first_payment_on, insurance, debit_account_id, pattern)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (asset_id) DO UPDATE SET
                 principal = EXCLUDED.principal, annual_rate = EXCLUDED.annual_rate, months = EXCLUDED.months,
                 first_payment_on = EXCLUDED.first_payment_on, insurance = EXCLUDED.insurance,
                 debit_account_id = EXCLUDED.debit_account_id, pattern = EXCLUDED.pattern",
        )
        .bind(loan.asset_id.as_str())
        .bind(loan.principal)
        .bind(loan.annual_rate)
        .bind(i32::try_from(loan.months).context("Durée de prêt trop grande.")?)
        .bind(loan.first_payment_on)
        .bind(loan.insurance)
        .bind(loan.debit_account_id.as_ref().map(AssetId::as_str))
        .bind(loan.pattern.as_deref())
        .execute(&self.pool)
        .await
        .with_context(|| format!("Impossible d'écrire le prêt {}.", loan.asset_id))?;
        Ok(())
    }

    async fn delete(&self, asset_id: &AssetId) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM loans WHERE asset_id = $1")
            .bind(asset_id.as_str())
            .execute(&self.pool)
            .await
            .with_context(|| format!("Impossible de supprimer le prêt {asset_id}."))?;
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
            ("pret", AssetKind::Loan),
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
        let loans = PersistedLoans::new(db.pool.clone());
        let mut loan = Loan {
            asset_id: "pret".into(),
            principal: Decimal::from(200_000),
            annual_rate: "3.5".parse().unwrap(),
            months: 240,
            first_payment_on: NaiveDate::from_ymd_opt(2024, 1, 5).unwrap(),
            insurance: Decimal::from(25),
            debit_account_id: Some("compte".into()),
            pattern: Some("pret immo".into()),
        };
        loans.write(&loan).await.unwrap();
        assert_eq!(
            loans.read(&"pret".into()).await.unwrap(),
            Some(loan.clone())
        );

        loan.months = 180;
        loan.debit_account_id = None;
        loan.pattern = None;
        loans.write(&loan).await.unwrap();
        assert_eq!(loans.read_all().await.unwrap(), vec![loan]);

        loans.delete(&"pret".into()).await.unwrap();
        assert_eq!(loans.read(&"pret".into()).await.unwrap(), None);
        db.drop_db().await;
    }
}
