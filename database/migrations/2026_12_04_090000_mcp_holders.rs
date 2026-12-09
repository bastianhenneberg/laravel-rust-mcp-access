use laravel::db::Transaction;

// Tokens and log entries belong to a holder of some kind, a user or, later, a service account, rather than to a
// row of `users`. Without the foreign key nothing deletes a holder's tokens along with it: `revoke_all_of` does...
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mcp_tokens", |table| {
            table.string("holder_type").length(32).default("user");
            table.big_integer("holder_id").nullable();
            // Which client last used it, written from step 6 on...
            table.string("last_client").nullable();
        })
        .await?;
    tx.query("UPDATE mcp_tokens SET holder_id = user_id")
        .statement()
        .await?;
    tx.schema()
        .alter("mcp_tokens", |table| {
            table.big_integer("holder_id").change();
            table.drop_constrained_foreign_id("user_id");
            table.index(["holder_type", "holder_id"]);
        })
        .await?;

    tx.schema()
        .alter("mcp_actions", |table| {
            table.string("holder_type").length(32).default("user");
            table.big_integer("holder_id").nullable();
            // Kept so an entry still says who it was after the holder is gone...
            table.string("holder_name").nullable();
            table.string("source").length(8).default("mcp");
        })
        .await?;
    tx.query(
        "UPDATE mcp_actions SET holder_id = user_id,
            holder_name = (SELECT name FROM users WHERE users.id = mcp_actions.user_id)",
    )
    .statement()
    .await?;
    tx.schema()
        .alter("mcp_actions", |table| {
            table.big_integer("holder_id").change();
            table.string("holder_name").change();
            // Takes the index on (user_id, created_at) with it...
            table.drop_constrained_foreign_id("user_id");
            // Read per holder and per token, newest first...
            table.index(["holder_type", "holder_id", "created_at"]);
            table.index(["token_id", "created_at"]);
        })
        .await
}
