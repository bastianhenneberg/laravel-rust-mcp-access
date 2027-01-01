//! The upgrade from 0.1: the tokens and the log as 0.1 kept them, moved by the migration that makes them API tokens.

mod common;
mod warnings;

/// The migration as 0.2.2 shipped it, which MySQL refused at the log's check.
#[path = "../database/migrations/2026_12_25_100000_mcp_actions_by_agents.rs"]
mod by_agents;
#[path = "../database/migrations/2026_12_03_160000_create_mcp_actions_table.rs"]
mod create_mcp_actions;
#[path = "../database/migrations/2026_12_03_150000_create_mcp_tokens_table.rs"]
mod create_mcp_tokens;
#[path = "../database/migrations/2026_12_04_090000_mcp_holders.rs"]
mod mcp_holders;
#[path = "../database/migrations/2026_12_05_100000_mcp_tokens_become_api_tokens.rs"]
mod upgrade;
#[path = "fixtures/mcp_tokens_become_api_tokens_0_2_2.rs"]
mod upgrade_0_2_2;

use std::process::Command;
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Area, Overseers, User};
use laravel::config::database::{ConnectionConfig, Source};
use laravel::db::AssertSqlSafe;
use laravel::db::{self, DatabaseManager, Driver, Json, Values, values};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};
use laravel_rust_mcp_access::{Access, McpAction, Origin, Outcome, access_of, reaches};
use laravel_rust_support::sha256_hex;
use serde_json::Value;
use tracing::subscriber::{DefaultGuard, Interest};
use warnings::Warnings;

/// The application after the upgrade, which still takes the tokens 0.1 issued. MySQL and MariaDB commit every change
/// of a table at once, the test's transaction with it, so there it runs on a database of the test's own, which
/// [`migrated`] builds.
fn upgraded() -> Application {
    let application = common::configure_without_database(
        |provider| provider.administered_by(Overseers::default()),
        common::api_tokens().accept_tokens_without_checksum(),
    );
    match own_database() {
        Some(url) => application.with_env("DATABASE_URL", url),
        None => application.refresh_database(),
    }
    .create()
}

/// On MySQL and MariaDB, the URL of a new database on the server `DATABASE_URL` names.
fn own_database() -> Option<String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let url = std::env::var("DATABASE_URL").ok()?;
    if !(url.starts_with("mysql:") || url.starts_with("mariadb:")) {
        return None;
    }
    let (server, _) = url.rsplit_once('/')?;
    let name = format!(
        "mcp_access_upgrade_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );

    Some(format!("{server}/{name}"))
}

/// Creates the test's own database and runs every migration on it, where it has one.
async fn migrated(app: &Application) -> laravel::Result<()> {
    let connection = db::default_connection()?;
    if undoes_table_changes(connection.driver()) {
        return Ok(());
    }
    let Source::Url(url) = &connection.configuration().source else {
        return Err(laravel::Error::msg("The test's own database is named in a URL."));
    };
    let (server, name) = url
        .rsplit_once('/')
        .ok_or_else(|| laravel::Error::msg("The URL names no database."))?;
    let server = app
        .resolve::<DatabaseManager>()
        .await
        .connect(ConnectionConfig::new(server))?;
    server
        .query(AssertSqlSafe(format!("CREATE DATABASE `{name}`")))
        .statement()
        .await?;
    app.command("migrate --force").await.assert_successful();

    Ok(())
}

/// Drops the test's own database, where it has one.
async fn without_own_database() -> laravel::Result<()> {
    let connection = db::default_connection()?;
    if undoes_table_changes(connection.driver()) {
        return Ok(());
    }
    let name = db::query!("SELECT DATABASE()")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::Error::msg("The connection uses no database."))?;
    connection
        .query(AssertSqlSafe(format!("DROP DATABASE `{name}`")))
        .statement()
        .await?;

    Ok(())
}

/// Whether a rolled back transaction undoes the changes of tables made in it: not on MySQL and MariaDB.
fn undoes_table_changes(driver: Driver) -> bool {
    matches!(driver, Driver::Postgres | Driver::Sqlite)
}

/// Back to the tables of 0.1, empty.
async fn as_in_0_1() -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.schema().drop("mcp_token_clients").await?;
        tx.schema().drop("mcp_actions").await?;
        create_mcp_tokens::migrate(tx).await?;
        create_mcp_actions::migrate(tx).await?;
        mcp_holders::migrate(tx).await
    })
    .await
}

struct OldToken {
    id: i64,
    name: String,
    plain: String,
}

impl OldToken {
    fn issued(id: i64, name: &str) -> Self {
        Self {
            id,
            name: name.to_owned(),
            plain: format!("cm_{id}_{}", old_secret(name)),
        }
    }
}

/// A token as 0.1 issued it: `cm_<id>_<secret>`, the secret's SHA-256 stored in hex.
async fn old_token(
    holder: &User,
    name: &str,
    areas: Value,
    read_only: bool,
    expires_at: Option<Timestamp>,
    last_client: Option<&str>,
) -> laravel::Result<OldToken> {
    let row = old_token_row(holder, name, areas, read_only, expires_at, last_client);
    let id = db::table("mcp_tokens").insert_get_id(row, "id").await?;

    Ok(OldToken::issued(id, name))
}

/// A token of 0.1 under `id`, an id a row of another table has as well. On PostgreSQL its table's sequence then moves
/// past `id`, as after any row stored under an id of its own, but never back: other tests' transactions, which this
/// one can't see, may have taken higher ids already.
async fn old_token_under(id: i64, holder: &User, name: &str) -> laravel::Result<OldToken> {
    let row = old_token_row(holder, name, json!(["notes"]), false, None, None).set("id", id);
    db::table("mcp_tokens").insert(row).await?;
    if db::default_connection()?.driver() == Driver::Postgres {
        db::query!(
            "SELECT setval(sequence, GREATEST(
                (SELECT MAX(id) FROM mcp_tokens),
                (SELECT last_value FROM pg_sequences
                    WHERE format('%I.%I', schemaname, sequencename) = sequence)
            )) FROM pg_get_serial_sequence('mcp_tokens', 'id') AS sequence"
        )
        .statement()
        .await?;
    }

    Ok(OldToken::issued(id, name))
}

fn old_token_row(
    holder: &User,
    name: &str,
    areas: Value,
    read_only: bool,
    expires_at: Option<Timestamp>,
    last_client: Option<&str>,
) -> Values {
    let now = laravel::now().timestamp();
    values! {
        holder_type: "user",
        holder_id: holder.id,
        name: name,
        secret_hash: sha256_hex(old_secret(name)),
        read_only: read_only,
        areas: Json(areas),
        expires_at: expires_at,
        last_used_at: now,
        last_client: last_client,
        created_at: now,
        updated_at: now,
    }
}

fn old_secret(name: &str) -> String {
    format!("{name:a>40}")
}

/// Revokes `token` as 0.1 did, by deleting it.
async fn revoked(token: &OldToken) -> laravel::Result<()> {
    let id = token.id;
    db::query!("DELETE FROM mcp_tokens WHERE id = {id}").statement().await?;

    Ok(())
}

async fn old_entry(holder: &User, token: Option<&OldToken>, source: &str, arguments: Value) -> laravel::Result<i64> {
    db::table("mcp_actions")
        .insert_get_id(
            values! {
                holder_type: "user",
                holder_id: holder.id,
                holder_name: holder.name.clone(),
                token_id: token.map(|token| token.id),
                token_name: token.map_or_else(|| "Laptop".to_owned(), |token| token.name.clone()),
                tool: "notes_add",
                arguments: Json(arguments),
                outcome: "done",
                source: source,
                created_at: laravel::now().timestamp(),
            },
            "id",
        )
        .await
}

/// The warnings the migrations of this test log; not the framework's, such as of a slow statement under load.
fn migration_warnings() -> Warnings {
    Warnings::from(concat!(env!("CARGO_CRATE_NAME"), "::"))
}

/// Makes `warnings` this thread's subscriber until the guard drops.
///
/// While at most one subscriber is set, tracing asks the thread that first reaches a log line whether anyone wants it,
/// and keeps the answer for every thread: another test's thread, which captures nothing, would leave this capture blind
/// to the line. A subscriber for the whole process that wants nothing yet asks to be asked again keeps tracing asking
/// each thread on its own.
fn capturing(warnings: &Warnings) -> DefaultGuard {
    static ASK_EACH_THREAD: Once = Once::new();
    ASK_EACH_THREAD.call_once(|| tracing::subscriber::set_global_default(AskEachThread).unwrap());
    tracing::subscriber::set_default(warnings.clone())
}

struct AskEachThread;

impl tracing::Subscriber for AskEachThread {
    fn register_callsite(&self, _: &'static tracing::Metadata<'static>) -> Interest {
        Interest::sometimes()
    }

    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        false
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, _: &tracing::Event<'_>) {}

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// Moves the tables of 0.1 over, as `laravel migrate` does.
async fn upgrade() -> laravel::Result<()> {
    db::transaction(async |tx| {
        upgrade::migrate(tx).await?;
        by_agents::migrate(tx).await
    })
    .await
}

/// Runs the migration, which fails after doing all its work and so rolls back.
async fn upgrade_rolled_back() {
    let failed = db::transaction(async |tx| {
        upgrade::migrate(tx).await?;
        Err::<(), _>(laravel::abort(500))
    })
    .await;

    assert!(failed.is_err());
}

/// The environment that names the one test a process of its own runs.
const ALONE: &str = "MCP_ACCESS_TEST_ALONE";

/// Whether this process is the one to run `test`. Otherwise this runs `test` in a process of its own, fails when that
/// process does or runs no test, and is `false`: a test that installs a subscriber for the whole process proves only
/// there what it would prove beside the others.
fn alone(test: &str) -> bool {
    if std::env::var(ALONE).is_ok_and(|alone| alone == test) {
        return true;
    }
    let run = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(ALONE, test)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success() && stdout.contains("1 passed"),
        "{test}:\n{stdout}\n{}",
        String::from_utf8_lossy(&run.stderr)
    );

    false
}

/// A warning of a change, under the migration's target, as it logs one.
fn warn_of_a_change() {
    tracing::warn!(target: concat!(env!("CARGO_CRATE_NAME"), "::upgrade"), changed = 1, "Something changed.");
}

#[test]
fn a_capture_sees_a_warning_another_thread_reached_first() {
    if !alone("a_capture_sees_a_warning_another_thread_reached_first") {
        return;
    }
    let warnings = migration_warnings();
    let listening = capturing(&warnings);

    std::thread::spawn(warn_of_a_change).join().unwrap();
    warn_of_a_change();

    drop(listening);
    assert_eq!(warnings.logged(), ["message=Something changed. changed=1"]);
}

async fn call(app: &Application, plain: &str, tool: &str) -> TestResponse {
    let arguments = if tool == "notes_add" {
        json!({ "body": "Milk" })
    } else {
        json!({})
    };
    app.post("/mcp")
        .header("authorization", format!("Bearer {plain}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }))
        .await
}

async fn ping(app: &Application, plain: &str) -> TestResponse {
    app.post("/mcp")
        .header("authorization", format!("Bearer {plain}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await
}

fn tool_names(response: &TestResponse) -> Vec<String> {
    response.json()["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

#[laravel::test(app = upgraded)]
async fn tokens_of_0_1_keep_working_as_api_tokens_with_the_same_reach(app: Application) -> laravel::Result<()> {
    migrated(&app).await?;
    let ada = User::named("Ada").await?;
    let olga = User::named("Olga").await?;
    // An API token the application issued before it upgraded, under an id an MCP token has, too.
    let earlier = ada.create_token("Deploy").abilities([common::NOTES]).await?;
    as_in_0_1().await?;
    let in_a_month = laravel::now().plus(30.days()).timestamp();
    let yesterday = laravel::now().minus(1.days()).timestamp();
    let clashing = old_token_under(earlier.token.id, &ada, "Clashing").await?;
    assert_eq!(clashing.id, earlier.token.id);
    let forever = old_token(
        &ada,
        "Forever",
        json!(["notes"]),
        false,
        None,
        Some("claude-code 2.1.0"),
    )
    .await?;
    let reading = old_token(&ada, "Reading", json!(["notes"]), true, Some(in_a_month), None).await?;
    let expired = old_token(&ada, "Expired", json!(["notes"]), false, Some(yesterday), None).await?;
    let gone = old_token(&ada, "Gone", json!(["notes"]), false, None, None).await?;
    revoked(&gone).await?;

    // A run that rolls back changes nothing, so it warns of nothing, while the same capture sees the next run's.
    let warnings = migration_warnings();
    let listening = capturing(&warnings);
    if undoes_table_changes(db::default_connection()?.driver()) {
        upgrade_rolled_back().await;
        assert_eq!(warnings.logged(), Vec::<String>::new());
    }
    db::transaction(async |tx| upgrade::migrate(tx).await).await?;
    drop(listening);
    let warnings = warnings.logged();

    // Each warning counts what changed for the holders, once it has.
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("never_expired=1"), "{warnings:?}");
    assert!(warnings[1].contains("left_behind=1"), "{warnings:?}");

    // The tokens are API tokens under their ids, their areas abilities, writing one of them.
    let forever_now = ApiToken::find_or_fail(forever.id).await?;
    assert!(reaches(&ada, &forever_now, Area::Notes).await?);
    assert_eq!(access_of(&forever_now), Access::ReadWrite);
    let days = (forever_now.expires_at.as_second() - laravel::now().timestamp().as_second() + 60) / 86_400;
    assert_eq!(
        days, 365,
        "a token that never expired works for the longest an API token may"
    );
    let reading_now = ApiToken::find_or_fail(reading.id).await?;
    assert_eq!(access_of(&reading_now), Access::Read);
    assert_eq!(reading_now.expires_at.as_second(), in_a_month.as_second());
    // An API token that had the id stays as it was.
    let earlier_now = ApiToken::find_or_fail(earlier.token.id).await?;
    assert_eq!(earlier_now.name, "Deploy");
    assert_eq!(ApiToken::query().count().await?, 4);
    assert!(ApiToken::query().find(gone.id).await?.is_none());

    // And they work with the plain text 0.1 showed, as far as they reached before.
    let listed = ping(&app, &forever.plain).await;
    listed.assert_ok();
    assert_eq!(tool_names(&listed), ["notes_list", "notes_add"]);
    assert_eq!(tool_names(&ping(&app, &reading.plain).await), ["notes_list"]);
    ping(&app, &clashing.plain).await.assert_unauthorized();
    ping(&app, &expired.plain).await.assert_unauthorized();
    ping(&app, &gone.plain).await.assert_unauthorized();
    ping(&app, earlier.plain_text_token.expose()).await.assert_ok();
    // Only a token issued without a checksum may come without one: a new one cut short is turned away.
    let new = olga.create_token("New").abilities([common::NOTES]).await?;
    let plain = new.plain_text_token.expose();
    ping(&app, plain).await.assert_ok();
    ping(&app, &plain[..plain.len() - 6]).await.assert_unauthorized();

    // They remember the client that used them last.
    let oversight = app
        .get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_ok()
        .json();
    let clients: Vec<&Value> = oversight["tokens"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|token| token["id"] == forever.id)
        .map(|token| &token["last_client"])
        .collect();
    assert_eq!(clients, [&json!("claude-code 2.1.0")]);

    // The old table is gone, and on PostgreSQL the next API token gets an id beyond every old one, the revoked one too.
    let dropped = db::table("mcp_tokens").count().await.unwrap_err();
    assert!(format!("{dropped:?}").contains("mcp_tokens"), "{dropped:?}");
    if db::default_connection()?.driver() == Driver::Postgres {
        assert!(new.token.id > gone.id, "{} after {}", new.token.id, gone.id);
    }

    without_own_database().await?;

    Ok(())
}

#[laravel::test(app = upgraded)]
async fn the_log_of_0_1_keeps_where_each_entry_came_from(app: Application) -> laravel::Result<()> {
    migrated(&app).await?;
    let ada = User::named("Ada").await?;
    let olga = User::named("Olga").await?;
    let earlier = ada.create_token("Deploy").abilities([common::NOTES]).await?;
    as_in_0_1().await?;
    let clashing = old_token_under(earlier.token.id, &ada, "Clashing").await?;
    assert_eq!(clashing.id, earlier.token.id);
    let forever = old_token(&ada, "Forever", json!(["notes"]), false, None, None).await?;
    let called = old_entry(
        &ada,
        Some(&forever),
        "mcp",
        json!({ "body": "Milk", "by": "the client chose it" }),
    )
    .await?;
    let clashed = old_entry(&ada, Some(&clashing), "mcp", json!({})).await?;
    let by_olga = old_entry(
        &ada,
        None,
        "web",
        json!({ "by": { "kind": "user", "id": olga.id, "name": "Olga" }, "name": "New" }),
    )
    .await?;
    let before_kinds = old_entry(&ada, None, "web", json!({ "by": { "id": olga.id, "name": "Olga" } })).await?;
    let unrecorded = old_entry(&ada, None, "web", json!(["New"])).await?;

    upgrade().await?;

    // The log tells calls of a token from changes in the browser, and a token that couldn't move no longer.
    let origin = async |id: i64| McpAction::find_or_fail(id).await.map(|action| action.origin());
    assert_eq!(
        origin(called).await?,
        Origin::Token {
            id: Some(forever.id),
            name: "Forever".to_owned()
        }
    );
    assert_eq!(
        McpAction::find_or_fail(called).await?.arguments.0,
        json!({ "body": "Milk", "by": "the client chose it" })
    );
    assert_eq!(
        origin(clashed).await?,
        Origin::Token {
            id: None,
            name: "Clashing".to_owned()
        }
    );
    for entry in [by_olga, before_kinds] {
        let Origin::Browser { by, name } = origin(entry).await? else {
            panic!("{entry} was made in the browser");
        };
        assert_eq!((by.kind.as_str(), by.id, name.as_str()), ("user", olga.id, "Olga"));
        assert!(McpAction::find_or_fail(entry).await?.arguments.0.get("by").is_none());
    }
    // An entry that kept no one isn't put down to its holder.
    assert_eq!(origin(unrecorded).await?, Origin::Unrecorded);
    assert_eq!(McpAction::find_or_fail(unrecorded).await?.arguments.0, json!(["New"]));

    without_own_database().await?;

    Ok(())
}

#[laravel::test(app = upgraded)]
async fn a_token_of_0_1_does_exactly_what_it_did(app: Application) -> laravel::Result<()> {
    migrated(&app).await?;
    let ada = User::named("Ada").await?;
    let mut root = User::named("Root").await?;
    update!(root { is_admin: true }).await?;
    as_in_0_1().await?;
    let tokens = [
        (
            old_token(&ada, "Writing", json!(["notes"]), false, None, None).await?,
            vec!["notes_list", "notes_add"],
        ),
        (
            old_token(&ada, "Reading", json!(["notes"]), true, None, None).await?,
            vec!["notes_list"],
        ),
        // Ada never reached the administration, whatever her token named.
        (
            old_token(&ada, "Hoping", json!(["notes", "admin"]), false, None, None).await?,
            vec!["notes_list", "notes_add"],
        ),
        (
            old_token(&root, "Admin", json!(["admin"]), false, None, None).await?,
            vec!["admin_users_count", "admin_request_shown"],
        ),
    ];
    upgrade().await?;

    let every = ["notes_list", "notes_add", "admin_users_count", "admin_request_shown"];
    for (token, reached) in &tokens {
        assert_eq!(tool_names(&ping(&app, &token.plain).await), *reached, "{}", token.name);
        for tool in every {
            let answer = call(&app, &token.plain, tool).await;
            answer.assert_ok();
            let refused = answer.json()["error"]["message"] == format!("Unknown tool: {tool}");
            assert_eq!(refused, !reached.contains(&tool), "{} calling {tool}", token.name);
        }
    }

    without_own_database().await?;

    Ok(())
}

/// MySQL refused the log's check that the migration asked for up to 0.2.2, after committing every other change of
/// its tables: run again, the migration adds the check and finishes.
#[laravel::test(app = upgraded)]
async fn an_upgrade_that_stopped_at_the_check_of_0_2_2_finishes(app: Application) -> laravel::Result<()> {
    migrated(&app).await?;
    let ada = User::named("Ada").await?;
    as_in_0_1().await?;
    let forever = old_token(&ada, "Forever", json!(["notes"]), false, None, None).await?;
    let called = old_entry(&ada, Some(&forever), "mcp", json!({ "body": "Milk" })).await?;
    let by_ada = old_entry(
        &ada,
        None,
        "web",
        json!({ "by": { "kind": "user", "id": ada.id, "name": "Ada" } }),
    )
    .await?;

    let connection = db::default_connection()?;
    let stopped = db::transaction(async |tx| upgrade_0_2_2::migrate(tx).await).await;
    if undoes_table_changes(connection.driver()) {
        // Elsewhere 0.2.2 upgraded at once, and there is nothing left to finish.
        assert!(stopped.is_ok(), "{stopped:?}");
        return Ok(());
    }
    let stopped = stopped.unwrap_err();
    assert!(
        format!("{stopped:?}").contains("mcp_actions_origin_check"),
        "{stopped:?}"
    );
    upgrade().await?;

    assert_eq!(
        tool_names(&ping(&app, &forever.plain).await),
        ["notes_list", "notes_add"]
    );
    let origin = async |id: i64| McpAction::find_or_fail(id).await.map(|action| action.origin());
    assert_eq!(
        origin(called).await?,
        Origin::Token {
            id: Some(forever.id),
            name: "Forever".to_owned()
        }
    );
    assert!(matches!(origin(by_ada).await?, Origin::Browser { by, .. } if by.id == ada.id));
    let both = create!(McpAction {
        holder_type: "user".to_owned(),
        holder_id: ada.id,
        holder_name: "Ada".to_owned(),
        token_name: Some("Laptop".to_owned()),
        by_type: Some("user".to_owned()),
        by_id: Some(ada.id),
        by_name: Some("Ada".to_owned()),
        tool: "notes_add".to_owned(),
        arguments: Json(json!({})),
        outcome: Outcome::Done,
        created_at: laravel::now().timestamp(),
    })
    .await
    .unwrap_err();
    assert!(format!("{both:?}").contains("mcp_actions_origin_check"), "{both:?}");
    assert!(!connection.schema().has_table("mcp_tokens").await?);
    assert!(
        !connection
            .schema()
            .has_index("mcp_actions", "mcp_actions_user_id_created_at_index")
            .await?
    );

    without_own_database().await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_log_keeps_a_token_who_made_the_change_or_an_agent(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let row = |token_name: Option<&str>, by_name: Option<&str>| {
        let (holder_id, token_name, by_name) = (ada.id, token_name.map(str::to_owned), by_name.map(str::to_owned));
        let by_id = by_name.as_ref().map(|_| ada.id);
        let by_type = by_name.as_ref().map(|_| "user");
        async move {
            create!(McpAction {
                holder_type: "user".to_owned(),
                holder_id,
                holder_name: "Ada".to_owned(),
                token_name,
                by_type: by_type.map(str::to_owned),
                by_id,
                by_name,
                tool: "notes_add".to_owned(),
                arguments: Json(json!({})),
                outcome: Outcome::Done,
                created_at: laravel::now().timestamp(),
            })
            .await
        }
    };

    row(Some("Laptop"), None).await?;
    row(None, Some("Ada")).await?;
    // Kept by 0.1 without who made it.
    row(None, None).await?;
    let half = create!(McpAction {
        holder_type: "user".to_owned(),
        holder_id: ada.id,
        holder_name: "Ada".to_owned(),
        by_name: Some("Ada".to_owned()),
        tool: "notes_add".to_owned(),
        arguments: Json(json!({})),
        outcome: Outcome::Done,
        created_at: laravel::now().timestamp(),
    })
    .await;
    let agent = |token_name: Option<&str>, by_name: Option<&str>, principal: Option<&str>, session: Option<&str>| {
        let by_id = by_name.map(|_| ada.id);
        let by_type = by_name.map(|_| "user".to_owned());
        let (token_name, by_name) = (token_name.map(str::to_owned), by_name.map(str::to_owned));
        let (agent_principal, agent_session) = (principal.map(str::to_owned), session.map(str::to_owned));
        async move {
            create!(McpAction {
                holder_type: "user".to_owned(),
                holder_id: ada.id,
                holder_name: "Ada".to_owned(),
                token_name,
                by_type,
                by_id,
                by_name,
                agent_principal,
                agent_session,
                tool: "notes_add".to_owned(),
                arguments: Json(json!({})),
                outcome: Outcome::Done,
                created_at: laravel::now().timestamp(),
            })
            .await
        }
    };
    let by_agent = agent(None, None, Some("job:42"), Some("support")).await?;
    agent(None, None, Some("person"), None).await?;
    assert_eq!(
        by_agent.origin(),
        Origin::Agent {
            principal: "job:42".to_owned(),
            session: Some("support".to_owned())
        }
    );
    for refused in [
        row(Some("Laptop"), Some("Ada")).await,
        half,
        agent(Some("Laptop"), None, Some("person"), None).await,
        agent(None, Some("Ada"), Some("person"), None).await,
        agent(None, None, None, Some("support")).await,
    ] {
        let refused = refused.unwrap_err();
        assert!(
            format!("{refused:?}").contains("mcp_actions_origin_check"),
            "{refused:?}"
        );
    }
    assert_eq!(McpAction::query().count().await?, 5);

    Ok(())
}
