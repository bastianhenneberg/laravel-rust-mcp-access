//! The routes for whoever looks after MCP: the switch for the whole installation and the state of each area.
//!
//! `GET /mcp/settings` shows them, `PATCH` moves the switches it names, as the page does, and `PUT` replaces them all.
//!
//! A client that asks for JSON gets JSON: the switches, and after a change the switches as stored. Without the `ui`
//! feature every client gets JSON. With it, a browser gets the page, and after a change the page again with
//! `flash.toast`: `{ "type": "success", "message": "mcp-access.settings.saved" }`, a key of the package's own wording
//! for the application to translate and show.
//!
//! Before a change that opens something, the application may ask for a confirmation with
//! [`McpAdministration::confirm_opening`](crate::McpAdministration::confirm_opening).
//!
//! These routes are not behind the switch they change, so MCP can be switched on again where it was switched off.

use std::collections::BTreeMap;

#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::lang;
use laravel::prelude::*;
use laravel::validation::{Sometimes, ValidRequest};
use laravel_rust_api_tokens::Text;
use serde::Serialize;

use crate::area::Areas;
use crate::oversight::Administration;
use crate::settings::{Changes, Opener, Outcome, Switched};
use crate::{AreaState, McpSettings, SETTINGS_CHANGED};

/// The switches as a client reads them: whether MCP answers, and each area with its state, in the order the
/// application declared them.
#[derive(Serialize)]
struct Switches {
    enabled: bool,
    areas: Vec<SwitchedArea>,
}

/// An area with the state it is switched to.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpSwitchedArea"))]
struct SwitchedArea {
    /// The name the application declared it with, such as `notes`.
    name: &'static str,
    /// What the page calls it, in English: the page translates it.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    label: Text,
    state: AreaState,
}

/// The settings page: the switch for the whole installation and the state of each area.
#[cfg(feature = "ui")]
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/mcp-access/Settings")]
struct SettingsPage {
    /// Whether MCP answers at all.
    enabled: bool,
    /// Each area with its state, in the order the application declared them.
    areas: Vec<SwitchedArea>,
    /// The states an area may take, in the order the page offers them.
    states: &'static [AreaState],
    /// Where `PATCH` stores the switches moved, and `PUT` all of them.
    action: String,
}

impl Switches {
    async fn current() -> laravel::Result<Self> {
        let settings = McpSettings::current().await?;
        let areas = laravel::resolve::<Areas>()
            .await?
            .iter()
            .map(|area| SwitchedArea {
                name: area.name,
                label: area.label,
                state: settings.state_of(area.name),
            })
            .collect();

        Ok(Self {
            enabled: settings.is_enabled(),
            areas,
        })
    }
}

/// What the settings page, or a client, sends: the switch, and the state of each area by name. An area not named is
/// on, a name no area has is ignored.
#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct SwitchedSettings {
    enabled: bool,
    #[serde(default)]
    areas: BTreeMap<String, AreaState>,
}

/// What the settings page, or a client, sends to move single switches; one left out stays as it is stored.
///
/// The `*_seen` fields are optional: the state the client showed before. With it, a switch sent as it was seen isn't
/// moved, and one that someone else moved to another state meanwhile is refused instead of overwritten.
#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub(crate) struct MovedSwitches {
    enabled: Sometimes<bool>,
    enabled_seen: Sometimes<bool>,
    /// The areas by name; a name no area has is ignored.
    areas: Sometimes<BTreeMap<String, AreaState>>,
    areas_seen: Sometimes<BTreeMap<String, AreaState>>,
}

impl MovedSwitches {
    /// The switches moved, of the areas `declared` names: any other area is another build's.
    fn changes(&self, declared: &Areas) -> Changes {
        let seen = self.areas_seen.present();
        let areas = self
            .areas
            .present()
            .into_iter()
            .flatten()
            .filter(|(name, _)| declared.find(name).is_some())
            .map(|(name, &to)| {
                let seen = seen.and_then(|seen| seen.get(name)).copied();
                (name.clone(), Switched { to, seen })
            })
            .collect();

        Changes {
            enabled: self.enabled.present().map(|&to| Switched {
                to,
                seen: self.enabled_seen.present().copied(),
            }),
            areas,
        }
    }
}

/// `GET /mcp/settings`: the switches, as the page or as JSON.
///
/// # Errors
///
/// When the stored switches can't be read.
pub async fn show(
    #[cfg_attr(
        not(feature = "ui"),
        expect(unused_variables, reason = "only the page asks what the client wants")
    )]
    request: Request,
) -> laravel::Result<Response> {
    let switches = Switches::current().await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        let page = SettingsPage {
            enabled: switches.enabled,
            areas: switches.areas,
            states: AreaState::ALL,
            action: route!(update)?,
        };
        return Ok(page.render().into_response());
    }

    Ok(Json(switches).into_response())
}

/// `PUT /mcp/settings`: store the switches for every later request.
///
/// # Errors
///
/// `422` for a state no area takes; what
/// [`McpAdministration::confirm_opening`](crate::McpAdministration::confirm_opening) answers to a change that opens
/// something; or when the switches can't be stored.
pub async fn update(input: ValidRequest<SwitchedSettings>) -> laravel::Result<Response> {
    let (switched, request) = input.into_parts();
    let declared = laravel::resolve::<Areas>().await?;
    let administration = laravel::resolve::<Administration>().await?;
    // Only what is switched away from on is kept.
    let areas = switched
        .areas
        .into_iter()
        .filter(|(_, state)| *state != AreaState::On)
        .collect();
    let opener = Opener {
        administration: &administration,
        request: &request,
    };
    let outcome = McpSettings::switched(switched.enabled, areas)
        .save_declared(&declared, &opener)
        .await?;

    answer(&request, outcome).await
}

/// `PATCH /mcp/settings`: move the switches the request names, for every later request, and leave the others as they
/// are stored, also when someone else moved them since the page was opened.
///
/// # Errors
///
/// `422` for a state no area takes; `409` with [`SETTINGS_CHANGED`], as JSON, when someone else moved one of these
/// switches since it was seen, where the page shows a toast instead; what
/// [`McpAdministration::confirm_opening`](crate::McpAdministration::confirm_opening) answers to a change that opens
/// something; or when the switches can't be stored.
pub(crate) async fn change(input: ValidRequest<MovedSwitches>) -> laravel::Result<Response> {
    let (moved, request) = input.into_parts();
    let declared = laravel::resolve::<Areas>().await?;
    let administration = laravel::resolve::<Administration>().await?;
    let opener = Opener {
        administration: &administration,
        request: &request,
    };
    let outcome = moved.changes(&declared).store(Some(&opener)).await?;

    answer(&request, outcome).await
}

/// The page again with a toast, or for a client that reads JSON the switches as stored; the application's own answer
/// where it asks for a confirmation first.
async fn answer(
    #[cfg_attr(
        not(feature = "ui"),
        expect(unused_variables, reason = "only the page asks what the client wants")
    )]
    request: &Request,
    outcome: Outcome,
) -> laravel::Result<Response> {
    #[cfg(feature = "ui")]
    if !request.wants_json() {
        let (r#type, message) = match outcome {
            Outcome::Stored => ("success", "mcp-access.settings.saved"),
            Outcome::MovedMeanwhile => ("error", "mcp-access.settings.changed_meanwhile"),
            Outcome::Unconfirmed(answer) => return Ok(answer),
        };
        inertia::flash(
            "toast",
            crate::ui::Toast {
                r#type,
                message,
                replace: None,
            },
        )?;
        return Ok(redirect!(show).into_response());
    }

    match outcome {
        Outcome::Stored => Ok(Json(Switches::current().await?).into_response()),
        Outcome::MovedMeanwhile => Err(laravel::abort_with(409, lang::get!(SETTINGS_CHANGED))),
        Outcome::Unconfirmed(answer) => Ok(answer),
    }
}
