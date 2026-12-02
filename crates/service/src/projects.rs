//! Les projets financiers confrontés au prévisionnel. Des fonctions pures : le prévisionnel et le
//! matelas sont lus en amont.
//!
//! Un projet peut regrouper plusieurs dépenses : la personne rattache elle-même des opérations à un projet, et
//! l'application en tire la part déjà faite (la jauge). Cette part est dans le solde : elle sort de ce qu'il
//! reste à compter ([`remaining`]).
//!
//! Deux usages, deux règles :
//! - **la couche « avec projets »** ajoute au prévisionnel les projets *décidés* (statut « prévu »), selon
//!   le scénario : le prudent compte toute dépense mais seulement les gains certains ; l'attendu compte
//!   toute dépense et les gains certains ou probables ; le favorable compte tous les gains mais pas les
//!   dépenses incertaines. Une idée n'y entre jamais, un projet fait est déjà dans le solde ;
//! - **la faisabilité** d'une dépense se juge dans le scénario prudent : le solde, une fois retranchés
//!   ce projet et ceux qui le précèdent dans l'ordre de priorité (idées comprises), doit rester au-dessus
//!   du matelas de l'échéance à la fin de l'horizon. Un gain ne se juge pas : il n'est pas à financer.

use budget::month_start;
use chrono::NaiveDate;
use project::{Certainty, Project, ProjectStatus};
use rust_decimal::{Decimal, RoundingStrategy};
use shared::ProjectId;
use std::collections::HashMap;
use transaction::Transaction;

use crate::forecast::{Forecast, Scenarios};

/// Les opérations rattachées à chaque projet (les rattachements dont l'opération n'existe plus sont ignorés).
pub fn linked<'a>(
    links: &[(ProjectId, shared::TransactionId)],
    transactions: &'a [Transaction],
) -> HashMap<ProjectId, Vec<&'a Transaction>> {
    let by_id: HashMap<&shared::TransactionId, &Transaction> =
        transactions.iter().map(|t| (&t.id, t)).collect();
    let mut result: HashMap<ProjectId, Vec<&Transaction>> = HashMap::new();
    for (project, transaction) in links {
        if let Some(t) = by_id.get(transaction) {
            result.entry(project.clone()).or_default().push(t);
        }
    }
    for list in result.values_mut() {
        list.sort_by_key(|t| (t.booked_on, t.id.clone()));
    }
    result
}

/// Ce qui est déjà dépensé d'une dépense, ou déjà reçu d'un gain, d'après les opérations rattachées (toujours positif :
/// un remboursement rattaché vient en déduction, sans jamais passer sous zéro). Les opérations d'une autre devise
/// ne comptent pas.
pub fn spent(project: &Project, linked: &[&Transaction]) -> Decimal {
    let sum: Decimal = linked
        .iter()
        .filter(|t| t.amount.currency == project.amount.currency)
        .map(|t| {
            if project.is_expense() {
                -t.amount.amount
            } else {
                t.amount.amount
            }
        })
        .sum();
    sum.max(Decimal::ZERO)
}

/// Les projets réduits à ce qui reste à dépenser ou à recevoir : le déjà fait est dans le solde, le compter encore
/// serait le compter deux fois. Un projet entièrement couvert (ou dépassé) devient nul : ni compté, ni jugé.
pub fn remaining(
    projects: &[Project],
    linked: &HashMap<ProjectId, Vec<&Transaction>>,
) -> Vec<Project> {
    projects
        .iter()
        .map(|p| {
            let done = linked.get(&p.id).map_or(Decimal::ZERO, |l| spent(p, l));
            let mut p = p.clone();
            let left = (p.amount.amount.abs() - done).max(Decimal::ZERO);
            p.amount.amount = if p.is_expense() { -left } else { left };
            p
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Prudent,
    Expected,
    Favorable,
}

/// Ce que le projet ajoute au solde dans ce scénario de la couche « avec projets » (zéro s'il n'est pas compté).
fn counted(project: &Project, scenario: Scenario) -> Decimal {
    if project.status != ProjectStatus::Planned {
        return Decimal::ZERO;
    }
    let counts = match (project.is_expense(), project.certainty, scenario) {
        (true, Certainty::Uncertain, Scenario::Favorable) => false,
        (true, _, _) => true,
        (false, Certainty::Certain, _) => true,
        (false, Certainty::Probable, Scenario::Prudent) => false,
        (false, Certainty::Probable, _) => true,
        (false, Certainty::Uncertain, Scenario::Favorable) => true,
        (false, Certainty::Uncertain, _) => false,
    };
    if counts {
        project.amount.amount
    } else {
        Decimal::ZERO
    }
}

/// Ce que le projet pèse sur les suivants dans le jugement de faisabilité (scénario prudent) : toute dépense
/// encore à faire, idées comprises ; un gain seulement s'il est décidé et certain.
fn weight(project: &Project) -> Decimal {
    let counts = match project.status {
        ProjectStatus::Done | ProjectStatus::Abandoned => false,
        ProjectStatus::Idea | ProjectStatus::Planned => {
            project.is_expense()
                || (project.status == ProjectStatus::Planned
                    && project.certainty == Certainty::Certain)
        }
    };
    if counts {
        project.amount.amount
    } else {
        Decimal::ZERO
    }
}

/// Le mois du prévisionnel où tombe le projet : une échéance passée compte dans le mois en cours ; `None`
/// au-delà de l'horizon.
fn month_index(forecast: &Forecast, due_on: NaiveDate) -> Option<usize> {
    let first = forecast.months.first()?.month;
    let due = month_start(due_on).max(first);
    forecast.months.iter().position(|m| m.month == due)
}

/// Le prévisionnel avec les projets décidés (voir le module). Seuls les projets dans la devise du solde comptent.
pub fn apply(forecast: &Forecast, projects: &[Project]) -> Forecast {
    let currency = forecast.start_balance.currency;
    let dated: Vec<(usize, &Project)> = projects
        .iter()
        .filter(|p| p.amount.currency == currency)
        .filter_map(|p| Some((month_index(forecast, p.due_on)?, p)))
        .collect();
    let mut result = forecast.clone();
    for (index, month) in result.months.iter_mut().enumerate() {
        let sum = |scenario| -> Decimal {
            dated
                .iter()
                .filter(|(at, _)| *at <= index)
                .map(|(_, p)| counted(p, scenario))
                .sum()
        };
        let delta = Scenarios {
            low: sum(Scenario::Prudent),
            expected: sum(Scenario::Expected),
            high: sum(Scenario::Favorable),
        };
        month.balance = shift(month.balance, delta);
        month.net_worth = month.net_worth.map(|w| shift(w, delta));
    }
    result
}

fn shift(scenarios: Scenarios, delta: Scenarios) -> Scenarios {
    Scenarios {
        low: scenarios.low + delta.low,
        expected: scenarios.expected + delta.expected,
        high: scenarios.high + delta.high,
    }
}

/// Le verdict sur une dépense.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feasibility {
    /// Le solde reste au-dessus du matelas.
    Feasible,
    /// Le solde reste positif mais entame le matelas.
    Tight,
    /// Le solde passerait à découvert.
    Infeasible,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assessment {
    pub project_id: ProjectId,
    /// `None` : un gain, un projet fait ou abandonné, ou une échéance au-delà de l'horizon.
    pub feasibility: Option<Feasibility>,
    /// Le point le plus bas du solde prudent à partir de l'échéance, moins le niveau à tenir (matelas, ou zéro) :
    /// négatif quand le niveau n'est pas tenu.
    pub margin: Option<Decimal>,
    /// Le premier mois où la dépense devient faisable, quand elle ne l'est pas à son échéance.
    pub earliest: Option<NaiveDate>,
    /// Ce qu'il faudrait mettre de côté par mois, d'ici l'échéance, pour la tenir.
    pub monthly_saving: Option<Decimal>,
    /// L'échéance est plus loin que le prévisionnel.
    pub beyond_horizon: bool,
    /// Sans ce projet, le solde prudent passe déjà sous le niveau à tenir (à cause du prévisionnel ou des projets plus
    /// prioritaires) : le verdict ne tient pas qu'à lui.
    pub already_short: bool,
}

/// Le point le plus bas du solde prudent de `from` à la fin, avec `effects` (mois, montant) retranchés cumulativement.
fn lowest(base: &Forecast, effects: &[(usize, Decimal)], from: usize) -> Decimal {
    base.months
        .iter()
        .enumerate()
        .skip(from)
        .map(|(i, m)| {
            m.balance.low
                + effects
                    .iter()
                    .filter(|(at, _)| *at <= i)
                    .map(|(_, a)| *a)
                    .sum::<Decimal>()
        })
        .min()
        .unwrap_or(Decimal::ZERO)
}

/// Juge chaque projet, dans l'ordre de priorité (`projects` est classé du plus au moins prioritaire).
/// `base` : le prévisionnel sans projets ; `cushion` : le matelas, s'il y en a un.
pub fn assess(projects: &[Project], base: &Forecast, cushion: Option<Decimal>) -> Vec<Assessment> {
    let currency = base.start_balance.currency;
    let level = cushion.unwrap_or(Decimal::ZERO).max(Decimal::ZERO);
    let mut ranked: Vec<&Project> = projects.iter().collect();
    ranked.sort_by_key(|p| p.rank);

    let mut assessments = Vec::with_capacity(ranked.len());
    // Ce que les projets plus prioritaires retranchent déjà, avec leur mois.
    let mut before: Vec<(usize, Decimal)> = Vec::new();
    for project in ranked {
        let index = month_index(base, project.due_on);
        let evaluated =
            project.amount.currency == currency && project.status.is_open() && project.is_expense();
        let mut assessment = Assessment {
            project_id: project.id.clone(),
            feasibility: None,
            margin: None,
            earliest: None,
            monthly_saving: None,
            beyond_horizon: project.status.is_open() && index.is_none(),
            already_short: false,
        };
        if let (true, Some(due)) = (evaluated, index) {
            let mut effects = before.clone();
            effects.push((due, project.amount.amount));
            let low = lowest(base, &effects, due);
            assessment.already_short = lowest(base, &before, due) < level;
            assessment.margin = Some(low - level);
            assessment.feasibility = Some(if low >= level {
                Feasibility::Feasible
            } else if low >= Decimal::ZERO {
                Feasibility::Tight
            } else {
                Feasibility::Infeasible
            });
            if low < level {
                let months = Decimal::from(due.max(1));
                assessment.monthly_saving = Some(
                    ((level - low) / months)
                        .round_dp_with_strategy(2, RoundingStrategy::AwayFromZero),
                );
                assessment.earliest = (due + 1..base.months.len()).find_map(|later| {
                    let mut effects = before.clone();
                    effects.push((later, project.amount.amount));
                    (lowest(base, &effects, later) >= level).then(|| base.months[later].month)
                });
            }
        }
        if let (true, Some(due)) = (project.amount.currency == currency, index) {
            let w = weight(project);
            if !w.is_zero() {
                before.push((due, w));
            }
        }
        assessments.push(assessment);
    }
    assessments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forecast::ForecastMonth;
    use shared::{Currency, Money};

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn eur(amount: i64) -> Money {
        Money::new(Decimal::from(amount), Currency::Eur)
    }

    /// Un prévisionnel de `lows.len()` mois à partir de décembre 2026, dont le solde prudent est `lows`
    /// (l'attendu et le favorable valent 100 et 200 de plus).
    fn forecast(lows: &[i64]) -> Forecast {
        let mut month = day(2026, 12, 1);
        let months = lows
            .iter()
            .map(|low| {
                let m = ForecastMonth {
                    month,
                    planned_income: Decimal::ZERO,
                    planned_expenses: Decimal::ZERO,
                    variable_expenses: Decimal::ZERO,
                    balance: Scenarios {
                        low: Decimal::from(*low),
                        expected: Decimal::from(low + 100),
                        high: Decimal::from(low + 200),
                    },
                    net_worth: Some(Scenarios {
                        low: Decimal::from(low + 5_000),
                        expected: Decimal::from(low + 5_100),
                        high: Decimal::from(low + 5_200),
                    }),
                };
                month = budget::next_month(month);
                m
            })
            .collect();
        Forecast {
            start_balance: eur(lows[0]),
            variable: None,
            months,
        }
    }

    fn project(
        label: &str,
        rank: u32,
        amount: i64,
        due_on: NaiveDate,
        status: ProjectStatus,
        certainty: Certainty,
    ) -> Project {
        Project {
            id: ProjectId::from(label),
            label: label.into(),
            amount: eur(amount),
            due_on,
            rank,
            status,
            certainty,
        }
    }

    fn planned(label: &str, rank: u32, amount: i64, due_on: NaiveDate) -> Project {
        project(
            label,
            rank,
            amount,
            due_on,
            ProjectStatus::Planned,
            Certainty::Certain,
        )
    }

    #[test]
    fn la_couche_ajoute_les_projets_decides_a_partir_de_leur_mois() {
        let base = forecast(&[1_000; 6]);
        let layered = apply(&base, &[planned("Voyage", 1, -300, day(2027, 2, 10))]);
        let lows: Vec<i64> = layered
            .months
            .iter()
            .map(|m| i64::try_from(m.balance.low.mantissa()).unwrap())
            .collect();
        assert_eq!(lows, vec![1_000, 1_000, 700, 700, 700, 700]);
        // Le patrimoine suit le solde.
        assert_eq!(
            layered.months[2].net_worth.unwrap().expected,
            Decimal::from(5_800)
        );
        // Le prévisionnel d'origine n'a pas bougé.
        assert_eq!(base.months[2].balance.low, Decimal::from(1_000));
    }

    #[test]
    fn une_idee_un_projet_fait_ou_abandonne_ne_comptent_pas() {
        let base = forecast(&[1_000; 4]);
        for status in [
            ProjectStatus::Idea,
            ProjectStatus::Done,
            ProjectStatus::Abandoned,
        ] {
            let p = project("X", 1, -300, day(2027, 1, 5), status, Certainty::Certain);
            assert_eq!(apply(&base, &[p]), base, "{status:?}");
        }
    }

    #[test]
    fn la_certitude_decide_de_ce_qui_compte_selon_le_scenario() {
        let base = forecast(&[1_000; 3]);
        let on = day(2026, 12, 20);
        let gain = |certainty| project("Prime", 1, 500, on, ProjectStatus::Planned, certainty);
        let m = |p: Project| apply(&base, &[p]).months[0].balance;
        // Gain certain : partout. Probable : attendu et favorable. Incertain : favorable seulement.
        assert_eq!(m(gain(Certainty::Certain)).low, Decimal::from(1_500));
        assert_eq!(m(gain(Certainty::Probable)).low, Decimal::from(1_000));
        assert_eq!(m(gain(Certainty::Probable)).expected, Decimal::from(1_600));
        assert_eq!(m(gain(Certainty::Uncertain)).expected, Decimal::from(1_100));
        assert_eq!(m(gain(Certainty::Uncertain)).high, Decimal::from(1_700));
        // Une dépense incertaine : comptée sauf dans le favorable.
        let expense = project(
            "Travaux",
            1,
            -400,
            on,
            ProjectStatus::Planned,
            Certainty::Uncertain,
        );
        let b = m(expense);
        assert_eq!(
            (b.low, b.expected, b.high),
            (Decimal::from(600), Decimal::from(700), Decimal::from(1_200))
        );
    }

    #[test]
    fn une_echeance_passee_compte_dans_le_mois_en_cours_et_au_dela_de_l_horizon_jamais() {
        let base = forecast(&[1_000; 3]);
        let overdue = planned("En retard", 1, -100, day(2026, 6, 1));
        assert_eq!(
            apply(&base, &[overdue]).months[0].balance.low,
            Decimal::from(900)
        );
        let far = planned("Loin", 1, -100, day(2030, 1, 1));
        assert_eq!(apply(&base, &[far]), base);
    }

    #[test]
    fn une_depense_qui_laisse_le_matelas_intact_est_faisable() {
        let base = forecast(&[2_000; 6]);
        let result = assess(
            &[planned("Voyage", 1, -500, day(2027, 3, 1))],
            &base,
            Some(Decimal::from(1_000)),
        );
        assert_eq!(result[0].feasibility, Some(Feasibility::Feasible));
        assert_eq!(result[0].margin, Some(Decimal::from(500)));
        assert_eq!(result[0].monthly_saving, None);
        assert!(!result[0].already_short);
    }

    #[test]
    fn une_depense_qui_entame_le_matelas_est_juste_et_une_qui_decouvre_est_infaisable() {
        let base = forecast(&[2_000; 6]);
        let cushion = Some(Decimal::from(1_000));
        let tight = assess(&[planned("A", 1, -1_500, day(2027, 3, 1))], &base, cushion);
        assert_eq!(tight[0].feasibility, Some(Feasibility::Tight));
        assert_eq!(tight[0].margin, Some(Decimal::from(-500)));
        let infeasible = assess(&[planned("B", 1, -2_500, day(2027, 3, 1))], &base, cushion);
        assert_eq!(infeasible[0].feasibility, Some(Feasibility::Infeasible));
        // Sans matelas, seul le découvert compte.
        let none = assess(&[planned("A", 1, -1_500, day(2027, 3, 1))], &base, None);
        assert_eq!(none[0].feasibility, Some(Feasibility::Feasible));
    }

    #[test]
    fn la_priorite_decide_qui_est_finance_en_premier() {
        let base = forecast(&[2_000; 6]);
        let due = day(2027, 2, 1);
        let first = planned("Voiture", 1, -1_500, due);
        let second = planned("Voyage", 2, -1_000, due);
        let result = assess(&[second.clone(), first.clone()], &base, None);
        let verdict = |label: &str| {
            result
                .iter()
                .find(|a| a.project_id.as_str() == label)
                .unwrap()
                .feasibility
        };
        assert_eq!(verdict("Voiture"), Some(Feasibility::Feasible));
        // Une fois la voiture payée, il ne reste que 500 € : le voyage passe à découvert.
        assert_eq!(verdict("Voyage"), Some(Feasibility::Infeasible));
        // Le verdict suit l'ordre de priorité, pas l'ordre de la liste fournie.
        assert_eq!(result[0].project_id, first.id);
    }

    #[test]
    fn signale_un_previsionnel_deja_sous_le_niveau_sans_le_projet() {
        let base = forecast(&[400; 4]);
        let result = assess(
            &[planned("Voyage", 1, -100, day(2027, 1, 1))],
            &base,
            Some(Decimal::from(1_000)),
        );
        assert!(result[0].already_short);
        // Un projet qui fait passer sous le niveau un prévisionnel sain n'est pas dans ce cas.
        let healthy = forecast(&[2_000; 4]);
        let result = assess(
            &[planned("Voyage", 1, -1_500, day(2027, 1, 1))],
            &healthy,
            Some(Decimal::from(1_000)),
        );
        assert!(!result[0].already_short);
    }

    #[test]
    fn une_idee_prioritaire_pese_sur_les_suivants_mais_pas_un_gain_incertain() {
        let base = forecast(&[2_000; 6]);
        let due = day(2027, 2, 1);
        let idea = project(
            "Idée",
            1,
            -1_500,
            due,
            ProjectStatus::Idea,
            Certainty::Certain,
        );
        let me = planned("Moi", 2, -1_000, due);
        assert_eq!(
            assess(&[idea, me.clone()], &base, None)[1].feasibility,
            Some(Feasibility::Infeasible)
        );
        let gain = project(
            "Prime",
            1,
            5_000,
            due,
            ProjectStatus::Planned,
            Certainty::Probable,
        );
        assert_eq!(
            assess(&[gain, me.clone()], &base, None)[1].feasibility,
            Some(Feasibility::Feasible)
        );
        // Un gain certain et décidé finance, lui, les suivants.
        let sure = planned("Prime", 1, 5_000, due);
        let big = planned("Gros", 2, -6_000, due);
        assert_eq!(
            assess(&[sure, big], &base, None)[1].feasibility,
            Some(Feasibility::Feasible)
        );
    }

    #[test]
    fn un_gain_un_projet_clos_ou_trop_lointain_ne_se_juge_pas() {
        let base = forecast(&[500; 4]);
        let gain = planned("Prime", 1, 900, day(2027, 1, 1));
        let done = project(
            "Fait",
            2,
            -9_000,
            day(2027, 1, 1),
            ProjectStatus::Done,
            Certainty::Certain,
        );
        let far = planned("Loin", 3, -9_000, day(2035, 1, 1));
        let result = assess(&[gain, done, far], &base, None);
        assert!(
            result[..2]
                .iter()
                .all(|a| a.feasibility.is_none() && !a.beyond_horizon)
        );
        assert!(result[2].feasibility.is_none() && result[2].beyond_horizon);
    }

    #[test]
    fn propose_le_premier_mois_faisable_et_l_epargne_mensuelle_necessaire() {
        // Le solde monte de 500 € par mois : 1 000 € en décembre, 1 500 € en janvier…
        let base = forecast(&[1_000, 1_500, 2_000, 2_500, 3_000, 3_500]);
        let result = assess(
            &[planned("Voyage", 1, -2_000, day(2026, 12, 15))],
            &base,
            None,
        );
        let a = &result[0];
        assert_eq!(a.feasibility, Some(Feasibility::Infeasible));
        assert_eq!(a.margin, Some(Decimal::from(-1_000)));
        // Décembre est le mois en cours : un seul mois pour réunir 1 000 €.
        assert_eq!(a.monthly_saving, Some(Decimal::from(1_000)));
        // Déplacée en février (solde 2 000, dernier point 3 500 − 2 000 = 1 500 ≥ 0), elle passe ;
        // janvier ne suffit pas (1 500 − 2 000 < 0).
        assert_eq!(a.earliest, Some(day(2027, 2, 1)));
    }

    #[test]
    fn l_epargne_mensuelle_se_repartit_sur_les_mois_jusqu_a_l_echeance() {
        let base = forecast(&[1_000; 6]);
        let result = assess(
            &[planned("Voyage", 1, -1_600, day(2027, 3, 1))],
            &base,
            None,
        );
        // Échéance dans 3 mois, 600 € à trouver : 200 € par mois.
        assert_eq!(result[0].monthly_saving, Some(Decimal::from(200)));
        assert_eq!(result[0].earliest, None);
    }

    fn transaction(id: &str, amount: i64) -> Transaction {
        Transaction {
            id: shared::TransactionId::from(id),
            asset_id: "compte".into(),
            booked_on: day(2027, 4, 20),
            amount: eur(amount),
            label: "CB".into(),
            source: transaction::TransactionSource::Bank,
            category_id: None,
        }
    }

    fn links_of<'a>(
        project: &Project,
        transactions: &'a [Transaction],
    ) -> HashMap<ProjectId, Vec<&'a Transaction>> {
        let links: Vec<_> = transactions
            .iter()
            .map(|t| (project.id.clone(), t.id.clone()))
            .collect();
        linked(&links, transactions)
    }

    #[test]
    fn la_part_depensee_additionne_les_operations_rattachees() {
        let voyage = planned("Voyage", 1, -6_000, day(2027, 4, 15));
        let operations = [transaction("a", -1_000), transaction("b", -500)];
        let by_project = links_of(&voyage, &operations);
        assert_eq!(
            spent(&voyage, &by_project[&voyage.id]),
            Decimal::from(1_500)
        );
        // Un remboursement rattaché vient en déduction, sans passer sous zéro.
        let refund = [transaction("c", -100), transaction("d", 400)];
        let by_project = links_of(&voyage, &refund);
        assert_eq!(spent(&voyage, &by_project[&voyage.id]), Decimal::ZERO);
        // Pour un gain, ce sont les entrées qui comptent.
        let prime = planned("Prime", 1, 1_500, day(2027, 4, 15));
        let received = [transaction("e", 600)];
        let by_project = links_of(&prime, &received);
        assert_eq!(spent(&prime, &by_project[&prime.id]), Decimal::from(600));
    }

    #[test]
    fn un_rattachement_dont_l_operation_a_disparu_est_ignore() {
        let voyage = planned("Voyage", 1, -6_000, day(2027, 4, 15));
        let by_project = linked(&[(voyage.id.clone(), "absente".into())], &[]);
        assert!(by_project.is_empty());
    }

    #[test]
    fn il_ne_reste_a_compter_que_ce_qui_n_est_pas_deja_fait() {
        let voyage = planned("Voyage", 1, -6_000, day(2027, 4, 15));
        let operations = [transaction("a", -2_500)];
        let reduced = remaining(
            std::slice::from_ref(&voyage),
            &links_of(&voyage, &operations),
        );
        assert_eq!(reduced[0].amount.amount, Decimal::from(-3_500));
        // Dépassé : plus rien à compter, et le signe ne s'inverse pas.
        let over = [transaction("b", -7_000)];
        let reduced = remaining(std::slice::from_ref(&voyage), &links_of(&voyage, &over));
        assert_eq!(reduced[0].amount.amount, Decimal::ZERO);
        // Le projet enregistré n'est pas touché.
        assert_eq!(voyage.amount.amount, Decimal::from(-6_000));
    }

    #[test]
    fn la_part_deja_depensee_sort_des_previsions_et_de_la_faisabilite() {
        let base = forecast(&[1_000; 4]);
        let voyage = planned("Voyage", 1, -1_500, day(2027, 1, 10));
        // Entier : 1 500 € à retrancher, donc impossible avec 1 000 €.
        assert_eq!(
            assess(std::slice::from_ref(&voyage), &base, None)[0].feasibility,
            Some(Feasibility::Infeasible)
        );
        // 1 000 € déjà dépensés (donc déjà dans le solde) : il en reste 500, faisables.
        let operations = [transaction("a", -1_000)];
        let reduced = remaining(
            std::slice::from_ref(&voyage),
            &links_of(&voyage, &operations),
        );
        assert_eq!(
            assess(&reduced, &base, None)[0].feasibility,
            Some(Feasibility::Feasible)
        );
        assert_eq!(
            apply(&base, &reduced).months[2].balance.low,
            Decimal::from(500)
        );
        // Entièrement couvert : plus rien n'est compté ni jugé.
        let all = [transaction("b", -1_500)];
        let reduced = remaining(std::slice::from_ref(&voyage), &links_of(&voyage, &all));
        assert_eq!(apply(&base, &reduced), base);
        assert_eq!(assess(&reduced, &base, None)[0].feasibility, None);
    }
}
