//! The package's one switch: whether the MCP endpoint answers.

use laravel::feature::{RequireFeature, flag};

/// The switch for MCP in the whole installation, stored application-wide under `mcp-access`, on unless switched off.
///
/// Off, MCP is gone: the endpoint of [`routes`](crate::routes) answers `404`, as a path that doesn't exist, before it
/// says anything about a token; so do the pages of [`admin_routes`](crate::admin_routes), [`menu`](crate::menu) lists
/// only the settings, and the log records nothing, [`record_from_browser`](crate::record_from_browser) included. What
/// is stored stays: the tokens, the log and the areas' [states](crate::McpSettings) are all there again once it is back
/// on. Switch it on the page of [`settings_routes`](crate::settings_routes), which stays for that, with
/// `mcp-access:enable`, or in code:
///
/// ```no_run
/// use laravel::feature;
///
/// # async fn example() -> laravel::Result<()> {
/// feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
/// # Ok(())
/// # }
/// ```
#[flag(name = "mcp-access")]
pub fn endpoint() -> bool {
    true
}

/// Lets the package's routes answer while [`endpoint`] is on, and `404` otherwise.
pub(crate) fn while_switched_on() -> RequireFeature<endpoint> {
    RequireFeature::new(endpoint).otherwise(async || laravel::abort(404))
}
