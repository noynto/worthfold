use chrono::NaiveDate;
use project::{Project, ProjectProvider};
use rust_decimal::Decimal;
use service::projects::{Assessment, assess};
use shared::{Currency, Money};
use std::sync::Arc;
use transaction::{Transaction, TransactionProvider};

use crate::UseCaseError;
use crate::read_forecast::{self, ReadForecast};

pub struct ReadProjects {
    pub project_provider: Arc<dyn ProjectProvider>,
    pub transaction_provider: Arc<dyn TransactionProvider>,
    /// Le prévisionnel sans projets, sur lequel la faisabilité se juge.
    pub read_forecast: ReadForecast,
}

pub struct Query {
    pub today: NaiveDate,
    pub currency: Currency,
}

pub struct Row {
    pub project: Project,
    pub assessment: Assessment,
    /// Ce qui est déjà dépensé (ou reçu) d'après les opérations rattachées : la jauge, sur le montant du projet.
    pub spent: Decimal,
    /// Les opérations rattachées, de la plus ancienne à la plus récente.
    pub linked: Vec<Transaction>,
}

pub struct Output {
    /// Du plus au moins prioritaire.
    pub rows: Vec<Row>,
    /// Le niveau que le solde ne doit pas franchir pour qu'une dépense soit « faisable ».
    pub cushion: Option<Money>,
    /// Les opérations qu'aucun projet n'a encore, de la plus récente à la plus ancienne : de quoi en rattacher.
    pub candidates: Vec<Transaction>,
}

/// Combien d'opérations libres la page propose au plus : les plus récentes.
const CANDIDATES: usize = 200;

impl ReadProjects {
    pub async fn handle(&self, query: Query) -> Result<Output, UseCaseError> {
        let projects = self.project_provider.read_all().await?;
        let links = self.project_provider.read_links().await?;
        let transactions = self.transaction_provider.read_all().await?;
        let linked = service::projects::linked(&links, &transactions);
        // La faisabilité se juge sur ce qui reste à dépenser : le déjà fait est dans le solde.
        let remaining = service::projects::remaining(&projects, &linked);
        let base = self
            .read_forecast
            .handle(read_forecast::Query {
                today: query.today,
                currency: query.currency,
                with_projects: false,
            })
            .await?;
        let assessments = assess(
            &remaining,
            &base.forecast,
            base.cushion
                .map(|c| c.amount)
                .filter(|c| *c > Decimal::ZERO),
        );
        let rows = projects
            .into_iter()
            .filter_map(|project| {
                let assessment = assessments
                    .iter()
                    .find(|a| a.project_id == project.id)?
                    .clone();
                let rows_linked = linked.get(&project.id).map(Vec::as_slice).unwrap_or(&[]);
                Some(Row {
                    spent: service::projects::spent(&project, rows_linked),
                    linked: rows_linked.iter().map(|t| (*t).clone()).collect(),
                    project,
                    assessment,
                })
            })
            .collect();
        let taken: std::collections::HashSet<_> = links.iter().map(|(_, t)| t).collect();
        let mut candidates: Vec<Transaction> = transactions
            .iter()
            .filter(|t| t.amount.currency == query.currency && !taken.contains(&t.id))
            .cloned()
            .collect();
        candidates.sort_by(|a, b| (b.booked_on, &b.id).cmp(&(a.booked_on, &a.id)));
        candidates.truncate(CANDIDATES);
        Ok(Output {
            rows,
            cushion: base.cushion,
            candidates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asset::{Asset, AssetKind};
    use project::{Certainty, ProjectStatus};
    use shared::ValuationId;
    use testing::{
        InMemoryAssets, InMemoryBudget, InMemoryCategories, InMemoryLoans, InMemoryProjects,
        InMemoryRecurrence, InMemorySavings, InMemoryTransactions, InMemoryValuations,
    };
    use valuation::Valuation;

    fn eur(amount: i64) -> Money {
        Money::new(Decimal::from(amount), Currency::Eur)
    }

    fn project(label: &str, rank: u32, amount: i64, status: ProjectStatus) -> Project {
        Project {
            id: label.into(),
            label: label.into(),
            amount: eur(amount),
            due_on: NaiveDate::from_ymd_opt(2027, 3, 10).unwrap(),
            rank,
            status,
            certainty: Certainty::Certain,
        }
    }

    fn use_case(projects: Vec<Project>) -> ReadProjects {
        use_case_with(projects, Vec::new(), Vec::new())
    }

    fn use_case_with(
        projects: Vec<Project>,
        transactions: Vec<Transaction>,
        links: Vec<(shared::ProjectId, shared::TransactionId)>,
    ) -> ReadProjects {
        let transactions = Arc::new(InMemoryTransactions::with(transactions));
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let store: Arc<InMemoryProjects> = Arc::new(InMemoryProjects::with_links(projects, links));
        ReadProjects {
            project_provider: store.clone(),
            transaction_provider: transactions.clone(),
            read_forecast: ReadForecast {
                asset_provider: Arc::new(InMemoryAssets::with([Asset {
                    id: "compte".into(),
                    name: "Compte".into(),
                    kind: AssetKind::BankAccount,
                    currency: Currency::Eur,
                    bank_name: None,
                    account_number: None,
                }])),
                valuation_provider: Arc::new(InMemoryValuations::with([Valuation {
                    id: ValuationId::generate(),
                    asset_id: "compte".into(),
                    value: eur(3_000),
                    valued_on: today,
                }])),
                loan_provider: Arc::new(InMemoryLoans::default()),
                savings_provider: Arc::new(InMemorySavings::default()),
                project_provider: store,
                transaction_provider: transactions.clone(),
                category_provider: Arc::new(InMemoryCategories::default()),
                budget_provider: Arc::new(InMemoryBudget::default()),
                recurrence_provider: Arc::new(InMemoryRecurrence::default()),
            },
        }
    }

    #[tokio::test]
    async fn juge_chaque_depense_selon_l_ordre_de_priorite() {
        let output = use_case(vec![
            project("Voiture", 1, -2_500, ProjectStatus::Planned),
            project("Voyage", 2, -1_000, ProjectStatus::Planned),
            project("Prime", 3, 800, ProjectStatus::Planned),
        ])
        .handle(Query {
            today: NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(),
            currency: Currency::Eur,
        })
        .await
        .unwrap();
        let verdicts: Vec<_> = output
            .rows
            .iter()
            .map(|r| (r.project.label.as_str(), r.assessment.feasibility))
            .collect();
        // 3 000 € sur le compte : la voiture passe, le voyage ne passe plus une fois la voiture payée, la prime ne se juge pas.
        assert_eq!(
            verdicts,
            vec![
                ("Voiture", Some(service::projects::Feasibility::Feasible)),
                ("Voyage", Some(service::projects::Feasibility::Infeasible)),
                ("Prime", None),
            ]
        );
    }

    #[tokio::test]
    async fn la_couche_projets_du_previsionnel_suit_les_projets_decides() {
        let projects = vec![
            project("Voiture", 1, -2_500, ProjectStatus::Planned),
            project("Idée", 2, -1_000, ProjectStatus::Idea),
        ];
        let use_case = use_case(projects);
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let forecast = |with_projects| {
            use_case.read_forecast.handle(read_forecast::Query {
                today,
                currency: Currency::Eur,
                with_projects,
            })
        };
        let without = forecast(false).await.unwrap();
        let with = forecast(true).await.unwrap();
        assert_eq!(without.projects, 0);
        assert_eq!(with.projects, 1);
        // Mars 2027 (index 3) : la voiture est retranchée, l'idée non.
        assert_eq!(
            without.forecast.months[3].balance.expected - with.forecast.months[3].balance.expected,
            Decimal::from(2_500)
        );
    }

    #[tokio::test]
    async fn la_jauge_suit_les_operations_rattachees_et_le_reste_seul_est_compte() {
        let voyage = project("Voyage", 1, -2_500, ProjectStatus::Planned);
        let spent = |id: &str, amount: i64| Transaction {
            id: id.into(),
            asset_id: "compte".into(),
            booked_on: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            amount: eur(amount),
            label: id.into(),
            source: transaction::TransactionSource::Bank,
            category_id: None,
        };
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let use_case = use_case_with(
            vec![voyage],
            vec![
                spent("billets", -1_000),
                spent("hotel", -400),
                spent("libre", -50),
            ],
            vec![
                ("Voyage".into(), "billets".into()),
                ("Voyage".into(), "hotel".into()),
            ],
        );
        let output = use_case
            .handle(Query {
                today,
                currency: Currency::Eur,
            })
            .await
            .unwrap();
        let row = &output.rows[0];
        assert_eq!(row.spent, Decimal::from(1_400));
        assert_eq!(row.linked.len(), 2);
        // Seule l'opération sans projet reste proposée.
        assert_eq!(output.candidates.len(), 1);
        assert_eq!(output.candidates[0].id, "libre".into());
        // Dans les prévisions, il ne reste que 1 100 € à compter (mars 2027 est le 4e mois).
        let forecast = |with_projects| {
            use_case.read_forecast.handle(read_forecast::Query {
                today,
                currency: Currency::Eur,
                with_projects,
            })
        };
        let without = forecast(false).await.unwrap();
        let with = forecast(true).await.unwrap();
        assert_eq!(
            without.forecast.months[3].balance.expected - with.forecast.months[3].balance.expected,
            Decimal::from(1_100)
        );
    }
}
