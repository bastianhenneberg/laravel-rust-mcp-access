use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mcp_actions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // Kept after the token is revoked, with its name, so the log still says which one it was...
            table
                .foreign_id("token_id")
                .nullable()
                .references("mcp_tokens")
                .null_on_delete();
            table.string("token_name");
            table.string("tool");
            table.jsonb("arguments");
            table.string("outcome").length(16);
            table.timestamp("created_at");
            // Read per account, newest first, and pruned by age...
            table.index(["user_id", "created_at"]);
            table.index(["created_at"]);
        })
        .await
}
