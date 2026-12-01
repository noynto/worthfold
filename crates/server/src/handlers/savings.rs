//! Les conditions d'un livret : la page qui les saisit (`/assets/{id}/savings`), leur enregistrement et leur retrait,
//! et la vue qu'en montre la page de l'actif (résumé, estimation, versements à venir).

use application::{UseCaseError, UseCases, delete_savings, read_asset, save_savings};
use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use rust_decimal::Decimal;
use savings::MovementKind;
use serde::Deserialize;
use shared::Money;

use super::AppState;
use super::reply::{Reply, not_found, render, technical_page};
use super::views::{ErrorParams, date_label, parse_amount, today};
use crate::format;

/// Un nombre dans un champ de saisie : sans zéros inutiles, avec la virgule (`1,5`).
fn field_number(value: Decimal) -> String {
    value.normalize().to_string().replace('.', ",")
}

/// Les conditions d'un livret, son estimation et ses prochains mouvements, prêts à afficher.
pub(super) struct SavingsView {
    pub rate: String,
    /// « 200,00 € par mois, le 5 », ou rien sans versement régulier.
    pub deposit: Option<String>,
    /// « 22 950,00 € », avec la place qu'il reste, quand on connaît le solde.
    pub ceiling: Option<String>,
    /// « Le plafond est atteint au versement du 05/03/2027. »
    pub ceiling_note: Option<String>,
    pub account: Option<String>,
    pub pattern: Option<String>,
    /// « 12,30 € gagnés depuis le 1er janvier, ajoutés le 31 décembre. »
    pub accrued: Option<String>,
    /// D'où part l'estimation : « Estimé d'après le solde saisi le 28/11/2026. »
    pub basis: Option<String>,
    pub upcoming: Vec<MovementRow>,
    pub delete_confirm: String,
}

pub(super) struct MovementRow {
    pub date: String,
    pub label: &'static str,
    pub amount: String,
}

pub(super) fn savings_view(output: &read_asset::Output) -> Option<SavingsView> {
    let details = output.savings.as_ref()?;
    let terms = &details.savings;
    let currency = output.asset.currency;
    let money = |amount: Decimal| format::money(&Money::new(amount, currency));
    let estimate = details.estimate.as_ref();
    let account = terms.source_account_id.as_ref().map(|id| {
        output
            .accounts
            .iter()
            .find(|a| &a.id == id)
            .map_or_else(|| "compte supprimé".to_owned(), |a| a.name.clone())
    });
    Some(SavingsView {
        rate: format!("{} % par an", field_number(terms.annual_rate)),
        deposit: (!terms.monthly_deposit.is_zero()).then(|| {
            format!(
                "{} par mois, le {}",
                money(terms.monthly_deposit),
                terms.deposit_day
            )
        }),
        ceiling: terms.ceiling.map(|ceiling| match estimate {
            Some(e) => format!(
                "{} · {} de place",
                money(ceiling),
                money((ceiling - e.balance).max(Decimal::ZERO))
            ),
            None => money(ceiling),
        }),
        ceiling_note: estimate.and_then(|e| e.ceiling_reached_on).map(|date| {
            format!(
                "Le plafond est atteint au versement du {}.",
                date_label(date)
            )
        }),
        account,
        pattern: terms.pattern.clone(),
        accrued: estimate.filter(|e| e.accrued > Decimal::ZERO).map(|e| {
            format!(
                "{} d'intérêts gagnés, ajoutés au livret le 31 décembre",
                money(e.accrued)
            )
        }),
        basis: estimate.map(|e| {
            format!(
                "Estimé d'après le solde saisi le {}.",
                date_label(e.anchor.on)
            )
        }),
        upcoming: details
            .upcoming
            .iter()
            .map(|m| MovementRow {
                date: date_label(m.on),
                label: match m.kind {
                    MovementKind::Deposit => "Versement",
                    MovementKind::Interest => "Intérêts versés",
                },
                amount: money(m.amount),
            })
            .collect(),
        delete_confirm: format!(
            "Retirer les conditions de « {} » ? Le livret se valorise de nouveau à la main, sans estimation : les valorisations que tu as saisies restent.",
            output.asset.name
        ),
    })
}

// ── GET /assets/{id}/savings ─────────────────────────────────────────────────

#[derive(Template)]
#[template(path = "savings_page.html")]
struct SavingsPage {
    section: &'static str,
    id: String,
    name: String,
    /// Les valeurs actuelles des champs (vides pour de premières conditions).
    rate: String,
    deposit: String,
    day: String,
    ceiling: String,
    pattern: String,
    source_account_id: String,
    accounts: Vec<(String, String)>,
    error: Option<String>,
}

async fn read(app: &UseCases, id: String) -> Result<read_asset::Output, Box<Response>> {
    match app
        .read_asset
        .handle(read_asset::Query {
            asset_id: id.into(),
            today: today(),
        })
        .await
    {
        Ok(output) => Ok(output),
        Err(UseCaseError::Refusal(message)) => {
            Err(Box::new(not_found("Actif introuvable", &message)))
        }
        Err(e) => Err(Box::new(technical_page(e))),
    }
}

pub async fn get_savings_page(
    State(app): AppState,
    Path(id): Path<String>,
    Query(params): Query<ErrorParams>,
) -> Response {
    let output = match read(&app, id).await {
        Ok(output) => output,
        Err(response) => return *response,
    };
    if output.asset.kind != asset::AssetKind::SavingsBook {
        return not_found(
            "Pas un livret",
            "Seul un livret d'épargne a des conditions : change le type de cet actif pour « Livret d'épargne ».",
        );
    }
    let terms = output.savings.as_ref().map(|d| &d.savings);
    render(SavingsPage {
        section: "assets",
        id: output.asset.id.to_string(),
        name: output.asset.name.clone(),
        rate: terms.map_or_else(String::new, |t| field_number(t.annual_rate)),
        deposit: terms
            .filter(|t| !t.monthly_deposit.is_zero())
            .map_or_else(String::new, |t| field_number(t.monthly_deposit)),
        day: terms.map_or_else(|| "1".to_owned(), |t| t.deposit_day.to_string()),
        ceiling: terms
            .and_then(|t| t.ceiling)
            .map_or_else(String::new, field_number),
        pattern: terms.and_then(|t| t.pattern.clone()).unwrap_or_default(),
        source_account_id: terms
            .and_then(|t| t.source_account_id.as_ref())
            .map_or_else(String::new, ToString::to_string),
        accounts: output
            .accounts
            .iter()
            .map(|a| (a.id.to_string(), a.name.clone()))
            .collect(),
        error: params.error,
    })
}

// ── POST /assets/{id}/savings ────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct SavingsForm {
    annual_rate: String,
    #[serde(default)]
    monthly_deposit: String,
    #[serde(default)]
    deposit_day: String,
    #[serde(default)]
    ceiling: String,
    #[serde(default)]
    source_account_id: String,
    #[serde(default)]
    pattern: String,
}

pub async fn post_savings(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
    Form(form): Form<SavingsForm>,
) -> Response {
    let reply = Reply::new(&headers, &format!("/assets/{id}/savings"));
    let amount = |text: &str, what: &str| {
        parse_amount(text).ok_or_else(|| {
            format!("{what} « {text} » n'est pas un nombre : saisis par exemple 1 234,56.")
        })
    };
    let optional = |text: &str, what: &str| {
        if text.trim().is_empty() {
            Ok(None)
        } else {
            amount(text, what).map(Some)
        }
    };
    let parsed = (|| {
        Ok::<_, String>(save_savings::Command {
            asset_id: id.clone().into(),
            annual_rate: amount(&form.annual_rate, "Le taux")?,
            monthly_deposit: optional(&form.monthly_deposit, "Le versement")?
                .unwrap_or(Decimal::ZERO),
            deposit_day: if form.deposit_day.trim().is_empty() {
                1
            } else {
                form.deposit_day.trim().parse().map_err(|_| {
                    "Le jour du versement est un nombre entier de 1 à 31.".to_owned()
                })?
            },
            ceiling: optional(&form.ceiling, "Le plafond")?,
            source_account_id: Some(form.source_account_id.trim().to_owned())
                .filter(|a| !a.is_empty())
                .map(Into::into),
            pattern: form.pattern,
        })
    })();
    let command = match parsed {
        Ok(command) => command,
        Err(message) => return reply.refusal(&message),
    };
    match app.save_savings.handle(command).await {
        Ok(output) => reply.redirect(
            &format!("/assets/{id}"),
            &format!(
                "Conditions de « {} » enregistrées : sa valeur s'estime entre deux saisies.",
                output.name
            ),
        ),
        Err(e) => reply.error(e),
    }
}

// ── POST /assets/{id}/savings/delete ─────────────────────────────────────────

pub async fn post_savings_delete(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let reply = Reply::new(&headers, &format!("/assets/{id}"));
    match app
        .delete_savings
        .handle(delete_savings::Command {
            asset_id: id.clone().into(),
        })
        .await
    {
        Ok(output) => reply.redirect(
            &format!("/assets/{id}"),
            &format!("Conditions de « {} » retirées.", output.name),
        ),
        Err(e) => reply.error(e),
    }
}
