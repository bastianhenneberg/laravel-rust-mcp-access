//! Events the package dispatches when what is switched for MCP changes, for the application's listeners, such as an
//! audit log.
//!
//! Each is dispatched inside the transaction that makes the change, and only when something changed. Listen with
//! `#[listener(at_dispatch)]` to act in that transaction, so the change and what the listener writes are kept or undone
//! together. None says who made the change: a listener reads that from where it runs, as the request or command that
//! made it.

use laravel::event::Event;

use crate::McpSettings;

/// MCP as a whole was switched on or off, or an area's state changed: on the settings page, through
/// [`McpSettings::save`], or with `mcp-access:enable` and `mcp-access:disable`.
///
/// Compare the two with [`McpSettings::is_enabled`] and [`McpSettings::state`] for each of the application's areas.
#[derive(Debug, Clone, Event)]
#[non_exhaustive]
pub struct McpSettingsChanged {
    /// The switches before the change.
    pub before: McpSettings,
    /// The switches after it.
    pub after: McpSettings,
}

impl McpSettingsChanged {
    /// Dispatches the change from `before` to `after`, if they differ.
    pub(crate) async fn dispatch_if_changed(before: McpSettings, after: McpSettings) -> laravel::Result<()> {
        if before.switches_like(&after) {
            return Ok(());
        }

        Self { before, after }.dispatch().await
    }
}
