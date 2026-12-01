//! Les conditions d'un prêt : la page qui les saisit (`/assets/{id}/loan`), leur enregistrement et leur retrait,
//! et la vue qu'en montre la page de l'actif (résumé et tableau d'amortissement).

use application::{UseCaseError, UseCases, delete_loan, read_asset, save_loan};
use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use shared::Money;

use super::AppState;
use super::reply::{Reply, not_found, render, technical_page};
use super::views::{ErrorParams, date_label, iso_date, parse_amount, today};
use crate::format;

/// Un nombre dans un champ de saisie : sans zéros inutiles, avec la virgule (`3,5`).
fn field_number(value: Decimal) -> String {
    value.normalize().to_string().replace('.', ",")
}

/// Les conditions d'un prêt et son tableau, prêts à afficher sur la page de l'actif.
pub(super) struct LoanView {
    pub principal: String,
    pub rate: String,
    pub duration: String,
    pub first_payment: String,
    /// « 1 169,92 € par mois, assurance comprise ».
    pub payment: String,
    pub account: Option<String>,
    pub pattern: Option<String>,
    /// Le capital restant dû aujourd'hui, ou rien avant le déblocage.
    pub remaining: Option<String>,
    /// Ce qui reste à rembourser : nombre d'échéances et date de la dernière.
    pub left: String,
    pub interest_left: String,
    pub rows: Vec<InstallmentRow>,
    pub delete_confirm: String,
}

pub(super) struct InstallmentRow {
    pub number: u32,
    pub date: String,
    pub payment: String,
    pub interest: String,
    pub principal: String,
    pub remaining: String,
    /// L'échéance est passée : elle est déjà dans le patrimoine.
    pub past: bool,
}

pub(super) fn loan_view(output: &read_asset::Output, today: NaiveDate) -> Option<LoanView> {
    let details = output.loan.as_ref()?;
    let (loan, rows) = (&details.loan, &details.installments);
    let currency = output.asset.currency;
    let money = |amount: Decimal| format::money(&Money::new(amount, currency));
    let upcoming: Vec<_> = rows.iter().filter(|i| i.due_on > today).collect();
    // La mensualité qui s'applique maintenant : la prochaine, à défaut la dernière.
    let current = upcoming.first().copied().or(rows.last());
    let account = loan.debit_account_id.as_ref().map(|id| {
        output
            .accounts
            .iter()
            .find(|a| &a.id == id)
            .map_or_else(|| "compte supprimé".to_owned(), |a| a.name.clone())
    });
    Some(LoanView {
        principal: money(loan.principal),
        rate: format!("{} %", field_number(loan.annual_rate)),
        duration: format::count(loan.months as usize, "mois", "mois"),
        first_payment: date_label(loan.first_payment_on),
        payment: current.map_or_else(
            || "plus d'échéance".to_owned(),
            |i| {
                if loan.insurance.is_zero() {
                    format!("{} par mois", money(i.payment))
                } else {
                    format!(
                        "{} par mois, assurance comprise",
                        money(i.payment + loan.insurance)
                    )
                }
            },
        ),
        account,
        pattern: loan.pattern.clone(),
        remaining: details.remaining.map(money),
        left: match (upcoming.len(), upcoming.last()) {
            (0, _) | (_, None) => "Remboursé".to_owned(),
            (n, Some(last)) => format!(
                "{n} {} · dernière le {}",
                if n == 1 {
                    "échéance restante"
                } else {
                    "échéances restantes"
                },
                date_label(last.due_on)
            ),
        },
        interest_left: money(upcoming.iter().map(|i| i.interest).sum()),
        rows: rows
            .iter()
            .map(|i| InstallmentRow {
                number: i.number,
                date: date_label(i.due_on),
                payment: money(i.payment),
                interest: money(i.interest),
                principal: money(i.principal),
                remaining: money(i.remaining),
                past: i.due_on <= today,
            })
            .collect(),
        delete_confirm: format!(
            "Retirer les conditions de « {} » ? Le prêt se valorise de nouveau à la main : les valorisations que tu as saisies restent, celles que le tableau calculait disparaissent.",
            output.asset.name
        ),
    })
}

// ── GET /assets/{id}/loan ────────────────────────────────────────────────────

#[derive(Template)]
#[template(path = "loan_page.html")]
struct LoanPage {
    section: &'static str,
    id: String,
    name: String,
    /// Les valeurs actuelles des champs (vides pour de premières conditions).
    principal: String,
    rate: String,
    months: String,
    first_payment_on: String,
    insurance: String,
    pattern: String,
    debit_account_id: String,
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

pub async fn get_loan_page(
    State(app): AppState,
    Path(id): Path<String>,
    Query(params): Query<ErrorParams>,
) -> Response {
    let output = match read(&app, id).await {
        Ok(output) => output,
        Err(response) => return *response,
    };
    if !output.asset.kind.is_liability() {
        return not_found(
            "Pas un prêt",
            "Seul un prêt a des conditions : change le type de cet actif pour « Prêt ».",
        );
    }
    let loan = output.loan.as_ref().map(|d| &d.loan);
    render(LoanPage {
        section: "assets",
        id: output.asset.id.to_string(),
        name: output.asset.name.clone(),
        principal: loan.map_or_else(String::new, |l| field_number(l.principal)),
        rate: loan.map_or_else(String::new, |l| field_number(l.annual_rate)),
        months: loan.map_or_else(String::new, |l| l.months.to_string()),
        first_payment_on: loan.map_or_else(String::new, |l| iso_date(l.first_payment_on)),
        insurance: loan
            .filter(|l| !l.insurance.is_zero())
            .map_or_else(String::new, |l| field_number(l.insurance)),
        pattern: loan.and_then(|l| l.pattern.clone()).unwrap_or_default(),
        debit_account_id: loan
            .and_then(|l| l.debit_account_id.as_ref())
            .map_or_else(String::new, ToString::to_string),
        accounts: output
            .accounts
            .iter()
            .map(|a| (a.id.to_string(), a.name.clone()))
            .collect(),
        error: params.error,
    })
}

// ── POST /assets/{id}/loan ───────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct LoanForm {
    principal: String,
    annual_rate: String,
    months: String,
    first_payment_on: String,
    #[serde(default)]
    insurance: String,
    #[serde(default)]
    debit_account_id: String,
    #[serde(default)]
    pattern: String,
}

pub async fn post_loan(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
    Form(form): Form<LoanForm>,
) -> Response {
    let reply = Reply::new(&headers, &format!("/assets/{id}/loan"));
    let amount = |text: &str, what: &str| {
        parse_amount(text).ok_or_else(|| {
            format!("{what} « {text} » n'est pas un nombre : saisis par exemple 1 234,56.")
        })
    };
    let parsed = (|| {
        Ok::<_, String>(save_loan::Command {
            asset_id: id.clone().into(),
            principal: amount(&form.principal, "Le capital")?,
            annual_rate: amount(&form.annual_rate, "Le taux")?,
            months: form.months.trim().parse().map_err(|_| {
                "La durée est un nombre entier de mois, par exemple 240.".to_owned()
            })?,
            first_payment_on: NaiveDate::parse_from_str(&form.first_payment_on, "%Y-%m-%d")
                .map_err(|_| "La date de la première échéance est invalide.".to_owned())?,
            insurance: if form.insurance.trim().is_empty() {
                Decimal::ZERO
            } else {
                amount(&form.insurance, "L'assurance")?
            },
            debit_account_id: Some(form.debit_account_id.trim().to_owned())
                .filter(|a| !a.is_empty())
                .map(Into::into),
            pattern: form.pattern,
        })
    })();
    let command = match parsed {
        Ok(command) => command,
        Err(message) => return reply.refusal(&message),
    };
    match app.save_loan.handle(command).await {
        Ok(output) => reply.redirect(
            &format!("/assets/{id}"),
            &format!(
                "Conditions de « {} » enregistrées : le capital restant dû se calcule.",
                output.name
            ),
        ),
        Err(e) => reply.error(e),
    }
}

// ── POST /assets/{id}/loan/delete ────────────────────────────────────────────

pub async fn post_loan_delete(
    State(app): AppState,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let reply = Reply::new(&headers, &format!("/assets/{id}"));
    match app
        .delete_loan
        .handle(delete_loan::Command {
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
