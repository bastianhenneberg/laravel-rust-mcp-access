use laravel::db::schema::Blueprint;
use laravel::db::sqlx::AssertSqlSafe;
use laravel::db::{AnyTransaction, Driver, col};

// MCP clients sign in with API tokens now. A token of before, `cm_<id>_<secret>`, keeps working as the API token with
// the same id and the same hash of its secret, marked as issued without a checksum, so that only it may come without
// one: its areas become its abilities, `mcp:write` unless it only read, and one that never expired works for a year
// from now, the longest an API token may. A token whose id an API token already has can't move, and is counted in the
// log...
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    if stopped_at_the_origin_check(tx).await? {
        let driver = tx.driver();
        tx.schema()
            .alter("mcp_actions", |table| check_origin(table, driver))
            .await?;
    } else {
        tx.schema()
            .create("mcp_token_clients", |table| {
                table.id();
                table
                    .foreign_id("token_id")
                    .unique()
                    .references("api_tokens")
                    .cascade_on_delete();
                table.string("name");
                table.timestamps();
            })
            .await?;

        let sql = Sql::of(tx.driver());
        move_tokens(tx, &sql).await?;
        split_origins(tx, &sql).await?;
    }
    drop_shrunk_index(tx).await?;

    tx.schema().drop("mcp_tokens").await
}

/// Whether an earlier run of this migration stopped at the log's check. MySQL and MariaDB commit every schema change
/// at once, and MySQL refused the check this migration asked for up to 0.2.2: such a run left everything before the
/// check done, and the tokens of before still there. PostgreSQL and SQLite undo a failed migration whole.
async fn stopped_at_the_origin_check(tx: &mut AnyTransaction<'_>) -> laravel::Result<bool> {
    Ok(matches!(tx.driver(), Driver::MySql | Driver::MariaDb)
        && tx.schema().has_table("mcp_token_clients").await?
        && !tx.schema().has_column("mcp_actions", "source").await?)
}

/// MySQL and MariaDB kept the log's index on `(user_id, created_at)` when the migration `mcp_holders` dropped
/// `user_id`, as an index on `created_at` alone, beside the one the log already has.
async fn drop_shrunk_index(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    const SHRUNK: &str = "mcp_actions_user_id_created_at_index";
    if matches!(tx.driver(), Driver::MySql | Driver::MariaDb) && tx.schema().has_index("mcp_actions", SHRUNK).await? {
        tx.schema()
            .alter("mcp_actions", |table| table.drop_index(SHRUNK))
            .await?;
    }

    Ok(())
}

/// The tokens of before as API tokens. The SQL is put together only from this file's own constants.
async fn move_tokens(tx: &mut AnyTransaction<'_>, sql: &Sql) -> laravel::Result<()> {
    let never_expired = tx
        .query(
            "SELECT COUNT(*) FROM mcp_tokens m
            WHERE m.expires_at IS NULL AND NOT EXISTS (SELECT 1 FROM api_tokens a WHERE a.id = m.id)",
        )
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    if never_expired > 0 {
        tx.after_commit(move || async move {
            tracing::warn!(
                never_expired,
                "MCP tokens that never expired now expire in 365 days; their holders need new ones by then."
            );
            Ok(())
        })
        .await?;
    }
    tx.query(AssertSqlSafe(format!(
        "INSERT INTO api_tokens
            (id, holder_type, holder_id, name, secret_hash, abilities, expires_at, issued_without_checksum, last_used_at,
            created_at, updated_at)
        SELECT m.id, m.holder_type, m.holder_id, m.name, m.secret_hash, {abilities}, COALESCE(m.expires_at, {a_year}),
            {checksumless}, m.last_used_at, m.created_at, m.updated_at
        FROM mcp_tokens m
        WHERE NOT EXISTS (SELECT 1 FROM api_tokens a WHERE a.id = m.id)",
        abilities = sql.abilities,
        a_year = sql.a_year,
        checksumless = sql.yes,
    )))
    .statement()
    .await?;
    let left_behind = tx
        .query(AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM mcp_tokens m WHERE NOT ({MOVED})"
        )))
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    if left_behind > 0 {
        tx.after_commit(move || async move {
            tracing::warn!(
                left_behind,
                "MCP tokens whose id an API token already had stopped working; their holders need new ones."
            );
            Ok(())
        })
        .await?;
    }
    tx.query(AssertSqlSafe(format!(
        "INSERT INTO mcp_token_clients (token_id, name, created_at, updated_at)
        SELECT m.id, m.last_client, m.updated_at, m.updated_at FROM mcp_tokens m
        WHERE m.last_client IS NOT NULL AND {MOVED}"
    )))
    .statement()
    .await?;
    if tx.driver() == Driver::Postgres {
        // On Postgres, beyond every id an MCP token ever had, revoked ones too, so that no new token takes the id of an
        // old one. MySQL and SQLite go on from the highest id moved...
        tx.query(
            "SELECT setval(pg_get_serial_sequence('api_tokens', 'id'), GREATEST(
                (SELECT COALESCE(MAX(id), 0) FROM api_tokens),
                COALESCE(pg_sequence_last_value(pg_get_serial_sequence('mcp_tokens', 'id')::regclass), 0)
            ) + 1, false)",
        )
        .statement()
        .await?;
    }

    Ok(())
}

/// The log keeps the token's columns for a call through MCP, and who made it for a change in the browser.
async fn split_origins(tx: &mut AnyTransaction<'_>, sql: &Sql) -> laravel::Result<()> {
    tx.schema()
        .alter("mcp_actions", |table| {
            table.drop_foreign(["token_id"]);
            table.string("token_name").nullable().change();
            table.string("by_type").length(32).nullable();
            table.big_integer("by_id").nullable();
            table.string("by_name").nullable();
        })
        .await?;
    tx.query(AssertSqlSafe(format!(
        "UPDATE mcp_actions SET token_id = NULL
        WHERE token_id IN (SELECT m.id FROM mcp_tokens m WHERE NOT ({MOVED}))"
    )))
    .statement()
    .await?;
    // Who made a change in the browser was kept as `by` among its arguments, without a kind from before holders had
    // kinds, when both were users. An entry whose arguments weren't an object kept no one, and keeps no one...
    tx.query(AssertSqlSafe(format!(
        "UPDATE mcp_actions SET token_id = NULL, token_name = NULL,
            by_type = CASE WHEN {by_id} IS NULL THEN NULL ELSE COALESCE({by_kind}, holder_type) END,
            by_id = {by_id},
            by_name = CASE WHEN {by_id} IS NULL THEN NULL ELSE COALESCE({by_name}, '') END,
            arguments = CASE WHEN {by_id} IS NULL THEN arguments ELSE {without_by} END
        WHERE source = 'web'",
        by_kind = sql.by_field("kind"),
        by_id = sql.by_id,
        by_name = sql.by_field("name"),
        without_by = sql.without_by,
    )))
    .statement()
    .await?;

    let driver = tx.driver();
    tx.schema()
        .alter("mcp_actions", |table| {
            table.drop_column("source");
            table
                .foreign(["token_id"])
                .references("api_tokens", ["id"])
                .null_on_delete();
            check_origin(table, driver);
        })
        .await
}

/// Refuses an entry with both a token's columns and those of who made it in the browser, or with only part of either.
/// MySQL refuses a check on a column whose foreign key sets it to null, so there, and on MariaDB, `token_id` is left
/// out: the package writes it only together with `token_name`.
fn check_origin(table: &mut Blueprint, driver: Driver) {
    let nobody = col("by_type").is_null() & col("by_id").is_null() & col("by_name").is_null();
    let origin = match driver {
        Driver::MySql | Driver::MariaDb => {
            (col("token_name").is_not_null() & nobody.clone())
                | (col("token_name").is_null()
                    & col("by_type").is_not_null()
                    & col("by_id").is_not_null()
                    & col("by_name").is_not_null())
                | (col("token_name").is_null() & nobody)
        }
        Driver::Postgres | Driver::Sqlite => {
            (col("token_name").is_not_null() & nobody.clone())
                | (col("token_id").is_null()
                    & col("token_name").is_null()
                    & col("by_type").is_not_null()
                    & col("by_id").is_not_null()
                    & col("by_name").is_not_null())
                | (col("token_id").is_null() & col("token_name").is_null() & nobody)
        }
    };
    table.check("mcp_actions_origin_check", origin);
}

/// Whether the MCP token `m` moved: an API token has its id and the hash of its secret.
const MOVED: &str = "EXISTS (SELECT 1 FROM api_tokens a WHERE a.id = m.id AND a.secret_hash = m.secret_hash)";

/// What each database writes differently.
struct Sql {
    /// A token's abilities from its areas and whether it only read.
    abilities: &'static str,
    /// A year from now.
    a_year: &'static str,
    /// True, as a boolean column takes it.
    yes: &'static str,
    /// The id of who made a browser change, from `arguments`.
    by_id: &'static str,
    /// `arguments` without `by`.
    without_by: &'static str,
    /// A text field of `by`, with `{}` for its name.
    by_text: &'static str,
}

impl Sql {
    fn of(driver: Driver) -> Self {
        match driver {
            Driver::Postgres => Self {
                abilities: "CASE WHEN m.read_only THEN m.areas ELSE m.areas || '[\"mcp:write\"]'::jsonb END",
                a_year: "CURRENT_TIMESTAMP + INTERVAL '365 days'",
                yes: "TRUE",
                by_id: "(arguments -> 'by' ->> 'id')::bigint",
                without_by: "arguments - 'by'",
                by_text: "arguments -> 'by' ->> '{}'",
            },
            Driver::MySql | Driver::MariaDb => Self {
                abilities: "IF(m.read_only, m.areas, JSON_ARRAY_APPEND(m.areas, '$', 'mcp:write'))",
                a_year: "CURRENT_TIMESTAMP + INTERVAL 365 DAY",
                yes: "TRUE",
                by_id: "CAST(JSON_UNQUOTE(JSON_EXTRACT(arguments, '$.by.id')) AS SIGNED)",
                without_by: "JSON_REMOVE(arguments, '$.by')",
                by_text: "JSON_UNQUOTE(JSON_EXTRACT(arguments, '$.by.{}'))",
            },
            Driver::Sqlite => Self {
                abilities: "CASE WHEN m.read_only THEN m.areas ELSE json_insert(m.areas, '$[#]', 'mcp:write') END",
                a_year: "datetime('now', '+365 days')",
                yes: "1",
                by_id: "CAST(json_extract(arguments, '$.by.id') AS INTEGER)",
                without_by: "json_remove(arguments, '$.by')",
                by_text: "json_extract(arguments, '$.by.{}')",
            },
        }
    }

    fn by_field(&self, field: &str) -> String {
        self.by_text.replace("{}", field)
    }
}
