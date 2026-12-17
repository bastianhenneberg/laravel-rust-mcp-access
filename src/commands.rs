//! Console commands, so MCP can be looked after without any page: the log, its pruning and the switch. Tokens are API
//! tokens, issued, listed and revoked with the `api-tokens:` commands.

use laravel::console::{Console, command};
use laravel::{db, feature};

use crate::audit::LogKeeping;
use crate::events::McpSettingsChanged;
use crate::{McpAction, McpSettings, Origin, endpoint};

/// Show the latest entries of the MCP log.
#[command("mcp-access:log")]
pub async fn log(
    /// How many entries to show.
    #[arg(long, default_value_t = 50)]
    limit: u64,
    console: &mut Console,
) -> laravel::Result<()> {
    let entries = McpAction::query()
        .order_by(McpAction::id.desc())
        .limit(limit)
        .get()
        .await?;

    console.table(
        ["When", "Who", "Token", "Tool", "Outcome"],
        entries.iter().map(|entry| {
            [
                entry.created_at.to_string(),
                entry.holder_name.clone(),
                match entry.origin() {
                    Origin::Token { name, .. } => name,
                    Origin::Browser { name, .. } => format!("(browser: {name})"),
                    Origin::Unrecorded => "(browser)".to_owned(),
                },
                entry.tool.clone(),
                serde_json::to_value(entry.outcome)
                    .ok()
                    .and_then(|outcome| outcome.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            ]
        }),
    );

    Ok(())
}

/// Delete the log's entries past the time it keeps them. Scheduled daily by the package.
#[command("mcp-access:prune")]
pub async fn prune(console: &mut Console) -> laravel::Result<()> {
    let deleted = in_own_task(prune_old).await?;
    console.success(format!("Deleted {deleted} old entries."));

    Ok(())
}

/// Deletes the log's entries past the time it keeps them and says how many it deleted.
async fn prune_old() -> laravel::Result<u64> {
    let keep_for = laravel::resolve::<LogKeeping>().await?.keep_for;
    let deleted = crate::prune(laravel::now().timestamp().checked_sub(keep_for)?).await?;
    tracing::info!(deleted, "the MCP log deleted the entries older than it keeps");
    Ok(deleted)
}

/// Switch MCP on: the endpoint answers, and tokens work again.
#[command("mcp-access:enable")]
pub async fn enable(console: &mut Console) -> laravel::Result<()> {
    switch(true).await?;
    console.success("MCP is on.");

    Ok(())
}

/// Switch MCP off: the endpoint answers as a path that doesn't exist; tokens rest until it is on again.
#[command("mcp-access:disable")]
pub async fn disable(console: &mut Console) -> laravel::Result<()> {
    switch(false).await?;
    console.success("MCP is off.");

    Ok(())
}

async fn switch(enabled: bool) -> laravel::Result<()> {
    db::transaction(async |_| {
        let before = McpSettings::current().await?;
        if enabled {
            feature::activate(endpoint).await?;
        } else {
            feature::deactivate(endpoint).await?;
        }

        let after = before.clone().with_enabled(enabled);
        McpSettingsChanged::dispatch_if_changed(before, after).await
    })
    .await
}

/// Starts `work` in a task of its own, which begins at the foot of a thread's stack, and waits for it. The scheduler
/// runs a command deep in its own frames, which in a debug build of laravel-rust 0.4 take most of the 2 MiB of a
/// runtime's or a test's thread. The work's future is made and boxed only in the new task: made here, it would take a
/// frame of its size on the deep stack first.
async fn in_own_task<T, Work>(work: impl FnOnce() -> Work + Send + 'static) -> laravel::Result<T>
where
    T: Send + 'static,
    Work: Future<Output = laravel::Result<T>> + Send + 'static,
{
    laravel::task::spawn(async move { Box::pin(work()).await }).await?
}
