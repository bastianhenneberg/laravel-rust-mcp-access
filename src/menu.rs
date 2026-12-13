//! The package's pages for the application's menu, as data: where they show up is the application's decision.

use laravel::feature::{self, Feature as _};
use laravel::prelude::*;

use crate::switch::endpoint;

pub use laravel_rust_support::MenuItem;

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

    // A page whose routes the application didn't mount has no URL, and isn't listed: an application may mount
    // `settings_routes` without `admin_routes`, so the route's error here means "not mounted", not a fault.
    let mounted = pages.into_iter().filter_map(|(label, href)| Some((label, href.ok()?)));

    Ok(mounted
        .map(|(label, href)| MenuItem::new(label, href, endpoint::NAME))
        .collect())
}
