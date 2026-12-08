//! The package's pages for the application's menu, as data: where they show up is the application's decision.

use laravel::feature::{self, Feature as _};
use laravel::prelude::*;
use serde::Serialize;

use crate::switch::endpoint;

/// A page of the package an application may list in its menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MenuItem {
    /// The key of its name in the package's wording, such as `mcp-access.settings.title`.
    pub label: &'static str,
    /// Where it is, as the application mounted [`admin_routes`](crate::admin_routes) or
    /// [`settings_routes`](crate::settings_routes).
    pub href: String,
    /// The stored name of the flag that switches MCP, `mcp-access`: [`endpoint`](crate::endpoint).
    pub flag: &'static str,
}

/// The pages of the package the application mounted, in menu order.
///
/// While MCP is [switched off](crate::endpoint) only its settings, which stay to switch it on again: the other pages
/// answer `404` then. Who may open them is the application's to answer, through
/// [`McpAdministration`](crate::McpAdministration).
///
/// # Errors
///
/// When the switch can't be read.
pub async fn menu() -> laravel::Result<Vec<MenuItem>> {
    let settings = ("mcp-access.settings.title", route!(crate::administration::show));
    let pages = if feature::active(endpoint).await? {
        vec![
            (
                "mcp-access.overview.tokens_title",
                route!(crate::oversight::tokens::index),
            ),
            (
                "mcp-access.overview.actions_title",
                route!(crate::oversight::actions::index),
            ),
            settings,
        ]
    } else {
        vec![settings]
    };

    Ok(pages
        .into_iter()
        .filter_map(|(label, href)| {
            Some(MenuItem {
                label,
                href: href.ok()?,
                flag: endpoint::NAME,
            })
        })
        .collect())
}
