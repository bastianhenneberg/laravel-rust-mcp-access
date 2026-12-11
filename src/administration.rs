//! The routes for whoever looks after MCP: `GET /mcp/settings` and `PUT /mcp/settings`, the switch for the whole
//! installation and the state of each area.
//!
//! A client that asks for JSON gets JSON: the switches, and after a change the switches as stored. Without the `ui`
//! feature every client gets JSON. With it, a browser gets the page, and after a change the page again with
//! `flash.toast`: `{ "type": "success", "message": "mcp-access.settings.saved" }`, a key of the package's own wording for the
//! application to translate and show.
//!
//! These routes are not behind the switch they change, so MCP can be switched on again where it was switched off.

use std::collections::BTreeMap;

#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use crate::area::Areas;
use crate::{AreaState, McpSettings};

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
    /// What the page calls it.
    label: &'static str,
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
    /// Where `PUT` stores the switches.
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
/// `422` for a state no area takes, or when the switches can't be stored.
pub async fn update(input: ValidRequest<SwitchedSettings>) -> laravel::Result<Response> {
    let (switched, request) = input.into_parts();
    let declared = laravel::resolve::<Areas>().await?;
    // The page shows only this build's areas, so an area another build declares keeps the state stored for it: read
    // as on if it were dropped, it would open what was closed once a build with it runs again...
    let elsewhere = McpSettings::current()
        .await?
        .into_areas()
        .into_iter()
        .filter(|(name, _)| declared.find(name).is_none());
    // ...and of this build's areas, only what is switched away from on is kept.
    let areas = switched
        .areas
        .into_iter()
        .filter(|(name, state)| *state != AreaState::On && declared.find(name).is_some())
        .chain(elsewhere)
        .collect();
    McpSettings::switched(switched.enabled, areas).save().await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        inertia::flash(
            "toast",
            crate::ui::Toast {
                r#type: "success",
                message: "mcp-access.settings.saved",
                replace: None,
            },
        )?;
        return Ok(redirect!(show).into_response());
    }
    #[cfg(not(feature = "ui"))]
    let _ = request;

    Ok(Json(Switches::current().await?).into_response())
}
