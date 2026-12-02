//! La page Projets (`/projects`) : les gains et dépenses envisagés, classés par priorité, avec leur faisabilité
//! d'après le prévisionnel. Ajout, modification, déplacement et suppression y sont des formulaires de la page.

use application::{
    Feasibility, UseCases, delete_project, link_project_transactions, move_project, read_projects,
    save_project, unlink_project_transaction,
};
use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use chrono::NaiveDate;
use project::{Certainty, ProjectStatus};
use rust_decimal::Decimal;
use serde::Deserialize;
use shared::{Currency, Money};

use super::AppState;
use super::reply::{Reply, render, technical_page};
use super::views::{
    ErrorParams, date_label, iso_date, month_label, parse_amount, today, with_flash_consumed,
};
use crate::{flash, format};

/// Les projets sont tenus en euros (seule devise proposée, voir `docs/specs/net-worth.md`).
const CURRENCY: Currency = Currency::Eur;

fn status_label(status: ProjectStatus) -> &'static str {
    match status {
        ProjectStatus::Idea => "Idée",
        ProjectStatus::Planned => "Décidé",
        ProjectStatus::Done => "Fait",
        ProjectStatus::Abandoned => "Abandonné",
    }
}

fn certainty_label(certainty: Certainty) -> &'static str {
    match certainty {
        Certainty::Certain => "Certain",
        Certainty::Probable => "Probable",
        Certainty::Uncertain => "Incertain",
    }
}

struct ProjectRow {
    id: String,
    label: String,
    /// « −2 000,00 € » : le signe dit dépense ou gain.
    amount: String,
    negative: bool,
    due: String,
    status: &'static str,
    certainty: &'static str,
    gauge: Gauge,
    /// Les opérations rattachées, de la plus ancienne à la plus récente.
    linked: Vec<OperationRow>,
    /// Les opérations libres du même sens, que l'on peut rattacher (les plus récentes d'abord).
    candidates: Vec<OperationRow>,
    rank: u32,
    first: bool,
    last: bool,
    /// Le verdict, en une phrase ; absent pour un gain ou un projet clos.
    verdict: Option<Verdict>,
    /// Les valeurs actuelles du formulaire de modification.
    form_amount: String,
    is_gain: bool,
    form_due: String,
    status_code: &'static str,
    certainty_code: &'static str,
    delete_confirm: String,
}

/// La jauge d'un projet : la part déjà dépensée (ou reçue) sur son montant.
struct Gauge {
    /// « 1 400,00 € dépensés sur 6 000,00 € ».
    text: String,
    /// De 0 à 100 : la jauge ne déborde pas, le texte dit le dépassement.
    value: u32,
    percent: u32,
    /// `ok`, `done` (atteint) ou `over` (dépassé) : la couleur ; le texte le dit aussi.
    state: &'static str,
    /// « Reste 4 600,00 € », « Atteint », « Dépassé de 200,00 € ».
    status: String,
}

struct OperationRow {
    id: String,
    date: String,
    label: String,
    amount: String,
}

fn operation_row(t: &application::Transaction) -> OperationRow {
    OperationRow {
        id: t.id.to_string(),
        date: date_label(t.booked_on),
        label: t.label.clone(),
        amount: format::money(&t.amount),
    }
}

/// Combien d'opérations libres chaque projet propose au plus.
const CANDIDATES_PER_PROJECT: usize = 30;

fn gauge(project: &project::Project, spent: Decimal, money: &dyn Fn(Decimal) -> String) -> Gauge {
    let total = project.amount.amount.abs();
    let ratio = if total.is_zero() {
        Decimal::ZERO
    } else {
        spent / total * Decimal::from(100)
    };
    let percent = u32::try_from(ratio.round().max(Decimal::ZERO).mantissa()).unwrap_or(u32::MAX);
    let (done, over) = (spent >= total, spent > total);
    Gauge {
        text: format!(
            "{} {} sur {}",
            money(spent),
            if project.is_expense() {
                "dépensés"
            } else {
                "reçus"
            },
            money(total)
        ),
        value: percent.min(100),
        percent,
        state: if over {
            "over"
        } else if done {
            "done"
        } else {
            "ok"
        },
        status: if over {
            format!("Dépassé de {}", money(spent - total))
        } else if done {
            "Atteint".to_owned()
        } else {
            format!("Reste {}", money(total - spent))
        },
    }
}

struct Verdict {
    /// `ok`, `tight` ou `bad` : la couleur du verdict.
    tone: &'static str,
    headline: &'static str,
    detail: Vec<String>,
}

#[derive(Template)]
#[template(path = "projects_page.html")]
struct ProjectsPage {
    section: &'static str,
    rows: Vec<ProjectRow>,
    /// « Le matelas est de 3 000,00 € », ou rien sans matelas.
    level: String,
    error: Option<String>,
    flash: Option<String>,
    statuses: Vec<(&'static str, &'static str)>,
    certainties: Vec<(&'static str, &'static str)>,
}

#[derive(Template)]
#[template(path = "project_new_page.html")]
struct ProjectNewPage {
    section: &'static str,
    today_iso: String,
    statuses: Vec<(&'static str, &'static str)>,
    certainties: Vec<(&'static str, &'static str)>,
    error: Option<String>,
}

fn status_options() -> Vec<(&'static str, &'static str)> {
    ProjectStatus::ALL
        .iter()
        .map(|s| (s.code(), status_label(*s)))
        .collect()
}

fn certainty_options() -> Vec<(&'static str, &'static str)> {
    Certainty::ALL
        .iter()
        .map(|c| (c.code(), certainty_label(*c)))
        .collect()
}

/// GET /projects/new : la page d'ajout d'un projet.
pub async fn get_project_new_page(Query(params): Query<ErrorParams>) -> Response {
    render(ProjectNewPage {
        section: "projects",
        today_iso: iso_date(today()),
        statuses: status_options(),
        certainties: certainty_options(),
        error: params.error,
    })
}

fn verdict(row: &read_projects::Row, money: &dyn Fn(Decimal) -> String) -> Option<Verdict> {
    let a = &row.assessment;
    if a.beyond_horizon {
        return Some(Verdict {
            tone: "ok",
            headline: "Trop loin pour être jugé",
            detail: vec![format!(
                "L'échéance dépasse les {} mois du prévisionnel.",
                application::HORIZON_MONTHS
            )],
        });
    }
    let feasibility = a.feasibility?;
    let margin = a.margin.unwrap_or_default();
    let (tone, headline) = match feasibility {
        Feasibility::Feasible => ("ok", "Faisable"),
        Feasibility::Tight => ("tight", "Juste : entame le matelas"),
        Feasibility::Infeasible => ("bad", "Non faisable : découvert"),
    };
    let mut detail = Vec::new();
    match feasibility {
        Feasibility::Feasible => detail.push(format!(
            "Il resterait {} au-dessus du niveau à tenir, dans le scénario prudent.",
            money(margin)
        )),
        _ => detail.push(format!(
            "Il manquerait {} pour tenir le niveau, dans le scénario prudent.",
            money(-margin)
        )),
    }
    if a.already_short && feasibility != Feasibility::Feasible {
        detail.push(
            "Sans ce projet, le prévisionnel prudent est déjà sous ce niveau : le manque ne vient pas que de lui."
                .to_owned(),
        );
    }
    if let Some(saving) = a.monthly_saving {
        detail.push(format!(
            "À mettre de côté : {} par mois d'ici l'échéance.",
            money(saving)
        ));
    }
    if let Some(month) = a.earliest {
        detail.push(format!(
            "Faisable dès {} si tu la décales.",
            month_label(month)
        ));
    } else if feasibility != Feasibility::Feasible {
        detail.push("Aucun mois de l'horizon ne la rend faisable en l'état.".to_owned());
    }
    Some(Verdict {
        tone,
        headline,
        detail,
    })
}

/// GET /projects
pub async fn get_projects_page(
    State(app): AppState,
    headers: HeaderMap,
    Query(params): Query<ErrorParams>,
) -> Response {
    let today = today();
    let output = match app
        .read_projects
        .handle(read_projects::Query {
            today,
            currency: CURRENCY,
        })
        .await
    {
        Ok(output) => output,
        Err(e) => return technical_page(e),
    };
    let money = |amount: Decimal| format::money(&Money::new(amount, CURRENCY));
    let count = output.rows.len();
    let rows = output
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let p = &row.project;
            ProjectRow {
                id: p.id.to_string(),
                label: p.label.clone(),
                amount: format::money(&p.amount),
                negative: p.is_expense(),
                due: date_label(p.due_on),
                status: status_label(p.status),
                certainty: certainty_label(p.certainty),
                gauge: gauge(p, row.spent, &money),
                linked: row.linked.iter().map(operation_row).collect(),
                candidates: output
                    .candidates
                    .iter()
                    .filter(|t| (t.amount.amount < Decimal::ZERO) == p.is_expense())
                    .take(CANDIDATES_PER_PROJECT)
                    .map(operation_row)
                    .collect(),
                rank: p.rank,
                first: index == 0,
                last: index + 1 == count,
                verdict: verdict(row, &money),
                form_amount: p
                    .amount
                    .amount
                    .abs()
                    .normalize()
                    .to_string()
                    .replace('.', ","),
                is_gain: !p.is_expense(),
                form_due: iso_date(p.due_on),
                status_code: p.status.code(),
                certainty_code: p.certainty.code(),
                delete_confirm: format!("Supprimer le projet « {} » ?", p.label),
            }
        })
        .collect();
    let flash = flash::take(&headers);
    let had_flash = flash.is_some();
    let page = render(ProjectsPage {
        section: "projects",
        rows,
        level: output.cushion.map_or_else(String::new, |c| {
            format!(
                "Une dépense est « faisable » si le solde prudent reste au-dessus du matelas ({}).",
                format::money(&c)
            )
        }),
        statuses: status_options(),
        certainties: certainty_options(),
        error: params.error,
        flash,
    });
    with_flash_consumed(page, had_flash)
}

// ── POST /projects et POST /projects/{id} ────────────────────────────────────

#[derive(Deserialize)]
pub struct ProjectForm {
    label: String,
    /// `expense` ou `gain` : le montant saisi est toujours positif.
    kind: String,
    amount: String,
    due_on: String,
    status: String,
    certainty: String,
}

fn command(id: Option<&str>, form: &ProjectForm) -> Result<save_project::Command, String> {
    let amount = parse_amount(&form.amount)
        .filter(|a| *a > Decimal::ZERO)
        .ok_or_else(|| {
            format!(
                "Le montant « {} » n'est pas un nombre positif : saisis par exemple 1 234,56, le sens (dépense ou gain) se choisit à côté.",
                form.amount
            )
        })?;
    let due_on = NaiveDate::parse_from_str(form.due_on.trim(), "%Y-%m-%d")
        .map_err(|_| "L'échéance est une date : choisis-la dans le calendrier.".to_owned())?;
    Ok(save_project::Command {
        id: id.map(Into::into),
        label: form.label.clone(),
        amount: if form.kind == "gain" { amount } else { -amount },
        currency: CURRENCY,
        due_on,
        status: ProjectStatus::from_code(&form.status)
            .ok_or_else(|| "Ce statut n'existe pas.".to_owned())?,
        certainty: Certainty::from_code(&form.certainty)
            .ok_or_else(|| "Cette certitude n'existe pas.".to_owned())?,
    })
}

async fn save(
    app: &UseCases,
    id: Option<&str>,
    headers: &HeaderMap,
    form: ProjectForm,
) -> Response {
    // Un refus rouvre la page où le formulaire a été envoyé : la page d'ajout, ou la liste pour une modification.
    let reply = Reply::new(
        headers,
        if id.is_some() {
            "/projects"
        } else {
            "/projects/new"
        },
    );
    let command = match command(id, &form) {
        Ok(command) => command,
        Err(message) => return reply.refusal(&message),
    };
    match app.save_project.handle(command).await {
        Ok(output) => reply.redirect(
            "/projects",
            &format!(
                "Projet « {} » {}.",
                output.project.label,
                if output.created {
                    "ajouté en dernier dans l'ordre de priorité"
                } else {
                    "modifié"
                }
            ),
        ),
        Err(e) => reply.error(e),
    }
}

pub async fn post_project(
    State(app): AppState,
    headers: HeaderMap,
    Form(form): Form<ProjectForm>,
) -> Response {
    save(&app, None, &headers, form).await
}

pub async fn post_project_update(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
    Form(form): Form<ProjectForm>,
) -> Response {
    save(&app, Some(&id), &headers, form).await
}

// ── POST /projects/{id}/move ─────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct MoveForm {
    direction: String,
}

pub async fn post_project_move(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
    Form(form): Form<MoveForm>,
) -> Response {
    let reply = Reply::new(&headers, "/projects");
    let direction = match form.direction.as_str() {
        "up" => move_project::Direction::Up,
        "down" => move_project::Direction::Down,
        _ => return reply.refusal("Cette direction n'existe pas : monter ou descendre."),
    };
    match app
        .move_project
        .handle(move_project::Command {
            id: id.into(),
            direction,
        })
        .await
    {
        Ok(output) => reply.redirect(
            "/projects",
            &format!("Priorité de « {} » modifiée.", output.label),
        ),
        Err(e) => reply.error(e),
    }
}

// ── POST /projects/{id}/transactions et /projects/transactions/{id}/unlink ───

/// Les cases cochées arrivent sous le même nom (`transaction_id`, autant de fois que d'opérations) : un formulaire
/// à clés répétées, que `Form<struct>` ne sait pas lire.
pub async fn post_project_link(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let reply = Reply::new(&headers, "/projects");
    let Ok(fields) = serde_urlencoded::from_bytes::<Vec<(String, String)>>(&body) else {
        return reply.refusal("Le formulaire n'a pas pu être lu.");
    };
    let transaction_ids = fields
        .into_iter()
        .filter(|(key, _)| key == "transaction_id")
        .map(|(_, value)| value.into())
        .collect();
    match app
        .link_project_transactions
        .handle(link_project_transactions::Command {
            project_id: id.into(),
            transaction_ids,
        })
        .await
    {
        Ok(output) => reply.redirect(
            "/projects",
            &format!(
                "{} rattachée{} à « {} ».",
                format::count(output.linked, "opération", "opérations"),
                if output.linked == 1 { "" } else { "s" },
                output.label
            ),
        ),
        Err(e) => reply.error(e),
    }
}

pub async fn post_project_unlink(
    State(app): AppState,
    Path(transaction_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let reply = Reply::new(&headers, "/projects");
    match app
        .unlink_project_transaction
        .handle(unlink_project_transaction::Command {
            transaction_id: transaction_id.into(),
        })
        .await
    {
        Ok(output) => reply.redirect(
            "/projects",
            &format!("Opération détachée de « {} ».", output.label),
        ),
        Err(e) => reply.error(e),
    }
}

// ── POST /projects/{id}/delete ───────────────────────────────────────────────

pub async fn post_project_delete(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let reply = Reply::new(&headers, "/projects");
    match app
        .delete_project
        .handle(delete_project::Command { id: id.into() })
        .await
    {
        Ok(output) => reply.redirect(
            "/projects",
            &format!("Projet « {} » supprimé.", output.label),
        ),
        Err(e) => reply.error(e),
    }
}
