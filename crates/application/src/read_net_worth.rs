use std::sync::Arc;

use asset::{Asset, AssetProvider};
use chrono::NaiveDate;
use institution::InstitutionProvider;
use loan::LoanProvider;
use savings::SavingsProvider;
use shared::{Currency, CurrencyMismatch, Money};
use valuation::{Valuation, ValuationProvider};

use crate::UseCaseError;

pub struct ReadNetWorth {
    pub asset_provider: Arc<dyn AssetProvider>,
    pub valuation_provider: Arc<dyn ValuationProvider>,
    pub loan_provider: Arc<dyn LoanProvider>,
    pub savings_provider: Arc<dyn SavingsProvider>,
    pub institution_provider: Arc<dyn InstitutionProvider>,
}

pub struct Query {
    pub at: NaiveDate,
    pub currency: Currency,
}

pub struct Output {
    /// Le total, ou la raison pour laquelle il n'est pas calculable (des devises mélangées).
    /// Ce n'est pas un refus : la liste des actifs reste utile, pour corriger justement.
    pub total: Result<Money, CurrencyMismatch>,
    /// Avoirs et dettes, avec la même réserve que le total.
    pub breakdown: Result<service::Breakdown, CurrencyMismatch>,
    /// Chaque actif avec sa dernière valorisation connue (`None` si jamais valorisé).
    pub lines: Vec<Line>,
    /// Les noms des banques que l'on peut donner à un compte bancaire.
    pub bank_names: Vec<String>,
}

pub struct Line {
    pub asset: Asset,
    pub latest: Option<Valuation>,
}

impl ReadNetWorth {
    pub async fn handle(&self, query: Query) -> Result<Output, UseCaseError> {
        let assets = self.asset_provider.read_all().await?;
        // Un prêt dont on connaît les conditions se valorise tout seul : son capital restant dû se calcule.
        let loans = self.loan_provider.read_all().await?;
        let valuations = service::loans::with_scheduled_valuations(
            &assets,
            &loans,
            &self.valuation_provider.read_all().await?,
            query.at,
        );
        // Un livret dont on connaît les conditions s'estime depuis sa dernière valeur saisie.
        let valuations = service::savings::with_estimated_valuations(
            &assets,
            &self.savings_provider.read_all().await?,
            &valuations,
            query.at,
        );

        let total = service::net_worth(&assets, &valuations, query.at, query.currency);
        let breakdown = service::breakdown(&assets, &valuations, query.at, query.currency);
        let lines = assets
            .into_iter()
            .map(|asset| {
                let latest = service::latest_valuation(&asset, &valuations, query.at).cloned();
                Line { asset, latest }
            })
            .collect();

        let bank_names = self
            .institution_provider
            .read_all()
            .await?
            .into_iter()
            .map(|i| i.name)
            .collect();
        Ok(Output {
            total,
            breakdown,
            lines,
            bank_names,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asset::AssetKind;
    use rust_decimal::Decimal;
    use testing::{InMemoryAssets, InMemoryValuations};

    #[tokio::test]
    async fn calcule_le_patrimoine_net() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 9).unwrap();
        let assets = [
            Asset {
                id: "livret".into(),
                name: "Livret A".into(),
                kind: AssetKind::SavingsBook,
                currency: Currency::Eur,
                bank_name: None,
                account_number: None,
            },
            Asset {
                id: "pea".into(),
                name: "PEA".into(),
                kind: AssetKind::Securities,
                currency: Currency::Eur,
                bank_name: None,
                account_number: None,
            },
        ];
        let valuations = [
            Valuation {
                id: shared::ValuationId::generate(),
                asset_id: "livret".into(),
                value: Money::new(Decimal::from(5000), Currency::Eur),
                valued_on: day,
            },
            Valuation {
                id: shared::ValuationId::generate(),
                asset_id: "pea".into(),
                value: Money::new(Decimal::from(12000), Currency::Eur),
                valued_on: day,
            },
        ];
        let use_case = ReadNetWorth {
            asset_provider: Arc::new(InMemoryAssets::with(assets)),
            valuation_provider: Arc::new(InMemoryValuations::with(valuations)),
            loan_provider: Arc::new(testing::InMemoryLoans::default()),
            savings_provider: Arc::new(testing::InMemorySavings::default()),
            institution_provider: Arc::new(testing::InMemoryInstitutions::default()),
        };

        let output = use_case
            .handle(Query {
                at: day,
                currency: Currency::Eur,
            })
            .await
            .unwrap();

        assert_eq!(
            output.total,
            Ok(Money::new(Decimal::from(17000), Currency::Eur))
        );
        assert_eq!(output.lines.len(), 2);
    }

    #[tokio::test]
    async fn un_pret_aux_conditions_connues_vient_en_deduction_sans_valorisation_saisie() {
        use loan::Loan;
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let account = |id: &str, kind| Asset {
            id: id.into(),
            name: id.into(),
            kind,
            currency: Currency::Eur,
            bank_name: None,
            account_number: None,
        };
        let use_case = ReadNetWorth {
            asset_provider: Arc::new(InMemoryAssets::with([
                account("livret", AssetKind::SavingsBook),
                account("pret", AssetKind::Loan),
            ])),
            valuation_provider: Arc::new(InMemoryValuations::with([Valuation {
                id: shared::ValuationId::generate(),
                asset_id: "livret".into(),
                value: Money::new(Decimal::from(5000), Currency::Eur),
                valued_on: day(1, 2),
            }])),
            savings_provider: Arc::new(testing::InMemorySavings::default()),
            loan_provider: Arc::new(testing::InMemoryLoans::with([Loan {
                asset_id: "pret".into(),
                principal: Decimal::from(1200),
                annual_rate: Decimal::ZERO,
                months: 12,
                first_payment_on: day(2, 5),
                insurance: Decimal::ZERO,
                debit_account_id: None,
                pattern: None,
            }])),
            institution_provider: Arc::new(testing::InMemoryInstitutions::default()),
        };

        // Au 10 mai : quatre échéances de 100 € sont passées (février à mai), il reste 800 € dus.
        let output = use_case
            .handle(Query {
                at: day(5, 10),
                currency: Currency::Eur,
            })
            .await
            .unwrap();

        assert_eq!(
            output.total,
            Ok(Money::new(Decimal::from(5000 - 800), Currency::Eur))
        );
        let loan_line = output
            .lines
            .iter()
            .find(|l| l.asset.id == "pret".into())
            .unwrap();
        assert_eq!(
            loan_line.latest.as_ref().unwrap().value.amount,
            Decimal::from(-800)
        );
    }

    #[tokio::test]
    async fn un_livret_aux_conditions_connues_s_estime_depuis_sa_derniere_valeur_saisie() {
        use savings::Savings;
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let use_case = ReadNetWorth {
            asset_provider: Arc::new(InMemoryAssets::with([Asset {
                id: "livret".into(),
                name: "Livret A".into(),
                kind: AssetKind::SavingsBook,
                currency: Currency::Eur,
                bank_name: None,
                account_number: None,
            }])),
            valuation_provider: Arc::new(InMemoryValuations::with([Valuation {
                id: shared::ValuationId::generate(),
                asset_id: "livret".into(),
                value: Money::new(Decimal::from(1000), Currency::Eur),
                valued_on: day(1, 10),
            }])),
            loan_provider: Arc::new(testing::InMemoryLoans::default()),
            savings_provider: Arc::new(testing::InMemorySavings::with([Savings {
                asset_id: "livret".into(),
                annual_rate: Decimal::ZERO,
                monthly_deposit: Decimal::from(100),
                deposit_day: 5,
                ceiling: None,
                source_account_id: None,
                pattern: None,
            }])),
            institution_provider: Arc::new(testing::InMemoryInstitutions::default()),
        };

        // Du 10 janvier au 10 mai : quatre versements (5 février, 5 mars, 5 avril, 5 mai).
        let output = use_case
            .handle(Query {
                at: day(5, 10),
                currency: Currency::Eur,
            })
            .await
            .unwrap();

        assert_eq!(
            output.total,
            Ok(Money::new(Decimal::from(1400), Currency::Eur))
        );
    }
}
