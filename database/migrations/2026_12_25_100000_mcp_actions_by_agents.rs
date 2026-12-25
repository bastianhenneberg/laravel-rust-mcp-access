use laravel::db::schema::Blueprint;
use laravel::db::{Driver, Transaction, col};

// A call through one of the application's entrances comes from an agent, not a token: the log keeps whom it acted for
// and in which session...
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mcp_actions", |table| {
            table.string("agent_principal").length(256).nullable();
            table.string("agent_session").nullable();
        })
        .await?;

    let driver = tx.driver();
    tx.schema()
        .alter("mcp_actions", |table| {
            table.drop_check("mcp_actions_origin_check");
            check_origin(table, driver);
        })
        .await
}

/// Refuses an entry with the columns of more than one origin, a token's, those of who made it in the browser or an
/// agent's, or with only part of one. MySQL refuses a check on a column whose foreign key sets it to null, so there, and
/// on MariaDB, `token_id` is left out: the package writes it only together with `token_name`.
fn check_origin(table: &mut Blueprint, driver: Driver) {
    let no_token = match driver {
        Driver::MySql | Driver::MariaDb => col("token_name").is_null(),
        Driver::Postgres | Driver::Sqlite => col("token_id").is_null() & col("token_name").is_null(),
    };
    let nobody = col("by_type").is_null() & col("by_id").is_null() & col("by_name").is_null();
    let no_agent = col("agent_principal").is_null() & col("agent_session").is_null();
    let somebody = col("by_type").is_not_null() & col("by_id").is_not_null() & col("by_name").is_not_null();

    let origin = (col("token_name").is_not_null() & nobody.clone() & no_agent.clone())
        | (no_token.clone() & somebody & no_agent.clone())
        | (no_token.clone() & nobody.clone() & col("agent_principal").is_not_null())
        | (no_token & nobody & no_agent);
    table.check("mcp_actions_origin_check", origin);
}
