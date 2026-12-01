use std::sync::Arc;

use asset::{Asset, AssetKind, AssetProvider};
use chrono::NaiveDate;
use institution::InstitutionProvider;
use loan::{Installment, Loan, LoanProvider};
use rust_decimal::Decimal;
use savings::{Movement, Savings, SavingsProvider};
use shared::AssetId;
use valuation::{Valuation, ValuationProvider};

use crate::{NOT_FOUND, UseCaseError};

pub struct ReadAsset {
    pub asset_provider: Arc<dyn AssetProvider>,
    pub valuation_provider: Arc<dyn ValuationProvider>,
    pub loan_provider: Arc<dyn LoanProvider>,
    pub savings_provider: Arc<dyn SavingsProvider>,
    pub institution_provider: Arc<dyn InstitutionProvider>,
}

pub struct Query {
    pub asset_id: AssetId,
    /// La date du jour, fournie par l'appelant.
    pub today: NaiveDate,
}

pub struct Output {
    pub asset: Asset,
    /// L'historique de l'actif, de la plus récente à la plus ancienne valorisation.
    /// Deux saisies à la même date gardent leur ordre de saisie (la dernière saisie d'abord).
    /// Dès qu'il n'est pas vide, la devise et le sens de l'actif sont figés.
    pub valuations: Vec<Valuation>,
    /// Les noms des banques que l'on peut donner au compte.
    pub bank_names: Vec<String>,
    /// Les conditions du prêt et son tableau d'amortissement, pour un prêt dont on les connaît.
    pub loan: Option<LoanDetails>,
    /// Les conditions du livret et son estimation, pour un livret dont on les connaît.
    pub savings: Option<SavingsDetails>,
    /// Les comptes bancaires où un prêt peut être prélevé ou d'où part le versement d'un livret (de la devise de
    /// l'actif) : pour un prêt ou un livret seulement.
    pub accounts: Vec<Asset>,
}

pub struct SavingsDetails {
    pub savings: Savings,
    /// L'estimation d'aujourd'hui, à partir de la dernière valeur saisie (absente sans valeur saisie).
    pub estimate: Option<service::savings::Estimate>,
    /// Les versements et intérêts à venir, des plus proches aux plus lointains (une année au plus).
    pub upcoming: Vec<Movement>,
}

pub struct LoanDetails {
    pub loan: Loan,
    /// Toutes les échéances, de la première à la dernière, compte tenu des valorisations saisies à la main.
    pub installments: Vec<Installment>,
    /// Le capital restant dû aujourd'hui, en positif.
    pub remaining: Option<Decimal>,
}

impl ReadAsset {
    pub async fn handle(&self, query: Query) -> Result<Output, UseCaseError> {
        let asset = self
            .asset_provider
            .read(&query.asset_id)
            .await?
            .ok_or_else(|| UseCaseError::refusal(NOT_FOUND))?;
        // Le provider rend les valorisations dans l'ordre de saisie : un tri stable sur la date,
        // puis l'inversion, met la plus récente (et, à date égale, la dernière saisie) en tête.
        let mut valuations: Vec<Valuation> = self
            .valuation_provider
            .read_all()
            .await?
            .into_iter()
            .filter(|v| v.asset_id == asset.id)
            .collect();
        valuations.sort_by_key(|v| v.valued_on);
        valuations.reverse();
        let bank_names = self
            .institution_provider
            .read_all()
            .await?
            .into_iter()
            .map(|i| i.name)
            .collect();
        let (loan, accounts) = if matches!(asset.kind, AssetKind::Loan | AssetKind::SavingsBook) {
            let loan = if asset.kind == AssetKind::Loan {
                self.loan_provider.read(&asset.id).await?
            } else {
                None
            };
            let accounts = self
                .asset_provider
                .read_all()
                .await?
                .into_iter()
                .filter(|a| a.kind == AssetKind::BankAccount && a.currency == asset.currency)
                .collect();
            (loan, accounts)
        } else {
            (None, Vec::new())
        };
        let loan = loan.map(|loan| {
            // Les valorisations saisies à la main, de la plus ancienne à la plus récente : les points de départ.
            let manual: Vec<Valuation> = valuations.iter().rev().cloned().collect();
            LoanDetails {
                installments: service::loans::installments(&loan, &manual),
                remaining: service::loans::remaining_on(&loan, &manual, query.today),
                loan,
            }
        });
        let savings = if asset.kind == AssetKind::SavingsBook {
            self.savings_provider.read(&asset.id).await?
        } else {
            None
        };
        let savings = savings.map(|savings| {
            // Les valorisations saisies à la main, de la plus ancienne à la plus récente : les points de départ.
            let manual: Vec<Valuation> = valuations.iter().rev().cloned().collect();
            let horizon = query.today + chrono::Days::new(365);
            SavingsDetails {
                estimate: service::savings::estimate(&savings, &manual, query.today),
                upcoming: service::savings::movements_after(&savings, &manual, query.today)
                    .into_iter()
                    .filter(|m| m.on <= horizon)
                    .collect(),
                savings,
            }
        });
        Ok(Output {
            asset,
            valuations,
            bank_names,
            loan,
            savings,
            accounts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asset::AssetKind;
    use chrono::NaiveDate;
    use rust_decimal::Decimal;
    use shared::{Currency, Money};
    use testing::{InMemoryAssets, InMemoryValuations};

    fn valuation(id: &str, amount: i64, day: u32) -> Valuation {
        Valuation {
            id: shared::ValuationId::generate(),
            asset_id: id.into(),
            value: Money::new(Decimal::from(amount), Currency::Eur),
            valued_on: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
        }
    }

    #[tokio::test]
    async fn rend_l_historique_de_l_actif_du_plus_recent_au_plus_ancien() {
        let asset = Asset {
            id: "a".into(),
            name: "Livret".into(),
            kind: AssetKind::SavingsBook,
            currency: Currency::Eur,
            bank_name: None,
            account_number: None,
        };
        // Saisies dans le désordre, deux à la même date (la seconde corrige la première), une d'un autre actif.
        let valuations = [
            valuation("a", 100, 5),
            valuation("a", 50, 1),
            valuation("autre", 999, 9),
            valuation("a", 120, 5),
        ];
        let use_case = ReadAsset {
            savings_provider: Arc::new(testing::InMemorySavings::default()),
            loan_provider: Arc::new(testing::InMemoryLoans::default()),
            asset_provider: Arc::new(InMemoryAssets::with([asset])),
            valuation_provider: Arc::new(InMemoryValuations::with(valuations)),
            institution_provider: Arc::new(testing::InMemoryInstitutions::default()),
        };

        let output = use_case
            .handle(Query {
                asset_id: "a".into(),
                today: NaiveDate::from_ymd_opt(2026, 11, 28).unwrap(),
            })
            .await
            .unwrap();

        let amounts: Vec<_> = output.valuations.iter().map(|v| v.value.amount).collect();
        assert_eq!(
            amounts,
            [Decimal::from(120), Decimal::from(100), Decimal::from(50)]
        );
    }

    #[tokio::test]
    async fn refuse_un_actif_inconnu() {
        let use_case = ReadAsset {
            savings_provider: Arc::new(testing::InMemorySavings::default()),
            loan_provider: Arc::new(testing::InMemoryLoans::default()),
            asset_provider: Arc::new(InMemoryAssets::default()),
            valuation_provider: Arc::new(InMemoryValuations::default()),
            institution_provider: Arc::new(testing::InMemoryInstitutions::default()),
        };
        let result = use_case
            .handle(Query {
                asset_id: "x".into(),
                today: NaiveDate::from_ymd_opt(2026, 11, 28).unwrap(),
            })
            .await;
        assert!(matches!(result, Err(UseCaseError::Refusal(_))));
    }
}
