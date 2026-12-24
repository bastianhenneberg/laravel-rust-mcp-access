//! Writing calls at the same moment that hold each other up, as the application runs them: each request on a
//! connection of its own. Two calls change the same two notes in opposite order, so each waits for a row the other
//! holds; the database ends one of them, and the server runs it again from the start.
//!
//! Its own binary on a database of its own: the other tests run each on one connection of its own, in a transaction
//! that never commits, where two calls can't meet and the framework never runs a transaction again. What the calls
//! commit stays out of the database at `DATABASE_URL` and out of the tests' copies of it, as the test drops its
//! database before it checks anything. The database is named for the process, so that runs on the same server at once
//! don't share it.

#[expect(
    dead_code,
    reason = "this binary builds an application with a tool of its own and needs few of the shared helpers"
)]
mod common;
#[expect(dead_code, reason = "nothing here has to wait until a statement waits for a lock")]
mod own_database;
mod warnings;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Area, Note, User};
use laravel::db::{self, Driver};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Access, Called, Effect, McpAction, McpRequest, Outcome, Tool, schema};
use own_database::run;
use serde_json::{Map, Value};
use warnings::Warnings;

/// The beginning of the name of the test's own database.
const PREFIX: &str = "mcp_access_conflicts_";

/// Changes the note `first` and then the note `second`, after reading both, as a tool reads what it is asked to
/// change before it changes it. Where the database locks rows, it changes `second` only once another call holds it,
/// so the two calls of a pair always hold each other up.
struct ChangeTwoNotes;

/// How often [`ChangeTwoNotes`] ran, again runs included.
static CHANGES: AtomicUsize = AtomicUsize::new(0);

/// The notes a call of [`ChangeTwoNotes`] changed first, and so holds until it commits.
static HELD: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
struct TwoNotes {
    first: i64,
    second: i64,
}

impl Tool<User> for ChangeTwoNotes {
    fn name(&self) -> &'static str {
        "notes_change_two"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &User) -> String {
        "Changes two notes.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        schema::<TwoNotes>()
    }

    fn call<'a>(&'a self, _: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            CHANGES.fetch_add(1, Ordering::SeqCst);
            let notes: TwoNotes = serde_json::from_value(arguments)?;
            let mut first = Note::find_or_fail(notes.first).await?;
            let mut second = Note::find_or_fail(notes.second).await?;

            update!(first { body: "changed" }).await?;
            if db::default_connection()?.driver() != Driver::Sqlite {
                held(notes.first);
                wait_until_held(notes.second).await;
            }
            update!(second { body: "changed" }).await?;

            Ok(json!({ "changed": [notes.first, notes.second] }))
        })
    }
}

fn held(note: i64) {
    HELD.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(note);
}

/// Waits, at most ten seconds, until another call holds `note`. One that runs again finds it held at once.
async fn wait_until_held(note: i64) {
    for _ in 0..1000 {
        if HELD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&note)
        {
            return;
        }
        task::sleep(Duration::from_millis(10)).await;
    }
}

/// How often [`FailsEveryTime`] ran for the last call.
static RUNS: AtomicUsize = AtomicUsize::new(0);

/// Fails every time it runs, as its argument asks: `conflict` as a transaction the database ended for a serialization
/// failure (PostgreSQL) or a deadlock (MySQL, MariaDB), `lock wait` and `changed row` by MySQL's and MariaDB's own
/// numbers for a lock waited for in vain and a row changed since it was read, `missing table` as an error of another
/// kind.
struct FailsEveryTime;

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
struct Failure {
    failure: String,
}

impl Tool<User> for FailsEveryTime {
    fn name(&self) -> &'static str {
        "notes_fail_every_time"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &User) -> String {
        "Fails.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        schema::<Failure>()
    }

    fn call<'a>(&'a self, _: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            RUNS.fetch_add(1, Ordering::SeqCst);
            let Failure { failure } = serde_json::from_value(arguments)?;
            let statement = match (failure.as_str(), db::default_connection()?.driver()) {
                ("conflict", Driver::Postgres) => {
                    "DO $$ BEGIN RAISE EXCEPTION 'could not serialize access' USING ERRCODE = '40001'; END $$"
                }
                ("conflict", _) => "CALL meet_a_deadlock()",
                ("lock wait", _) => "CALL wait_for_a_lock_in_vain()",
                ("changed row", _) => "CALL find_a_row_changed()",
                _ => "SELECT * FROM no_such_table",
            };
            run(statement).await?;

            Ok(json!({}))
        })
    }
}

/// The application at `DATABASE_URL`, which only makes and drops the test's database.
fn beside_the_test_database() -> Application {
    common::configure_without_database(|provider| provider, common::api_tokens()).create()
}

/// The application on the test's database, each request on a connection of its own. What the limits count stays in
/// the memory of this run.
fn on_the_test_database() -> Application {
    common::configure_with_tools(
        |provider| provider,
        common::api_tokens(),
        || vec![Arc::new(ChangeTwoNotes), Arc::new(FailsEveryTime)],
    )
    .with_env("DATABASE_URL", own_database::url(PREFIX))
    .with_env("CACHE_STORE", "memory")
    .create()
}

#[laravel::test(app = beside_the_test_database)]
async fn calls_that_hold_each_other_up_run_again_until_done_or_told_to_try_again(
    _app: Application,
) -> laravel::Result<()> {
    let warnings = Warnings::from("laravel_rust_mcp_access::");
    tracing::subscriber::set_global_default(warnings.clone())?;
    let driver = db::default_connection()?.driver();
    own_database::drop_those_runs_left(driver, PREFIX).await?;
    own_database::make(driver, PREFIX).await?;

    let app = on_the_test_database();
    let answered = app.scope(async || call_at_once(&app, driver).await).await;
    drop(app);
    own_database::drop(driver, PREFIX).await?;
    let Answered {
        changed,
        failed,
        outcomes,
    } = answered?;

    // In each pair, the database ends one of the two, which runs again once the other is done. SQLite locks the whole
    // database at the first change, so there the second call of a pair waits and never meets the first.
    assert_eq!(changed.len(), 20);
    let runs = if driver == Driver::Sqlite { 20 } else { 30 };
    assert_eq!(CHANGES.load(Ordering::SeqCst), runs, "on {driver:?}");
    assert!(
        changed.iter().all(|answer| answer.starts_with(r#"{"changed""#)),
        "on {driver:?}: {changed:#?}"
    );

    // A call that meets a conflict on every attempt runs three times, and then its client is asked to try again; one
    // that fails for another reason runs once.
    for (failure, answer, runs) in &failed {
        let (expected, times) = if failure == "missing table" {
            ("[mcp-access.failed] Something went wrong.", 1)
        } else {
            (
                "[mcp-access.conflict] Others changed the same data at the same time. Nothing was changed; try again.",
                3,
            )
        };
        assert_eq!((answer.as_str(), *runs), (expected, times), "{failure} on {driver:?}");
    }
    // Each call that kept meeting conflicts is in the log with the kind of the database's error, not its text, which
    // names the statement.
    let warned = warnings.logged();
    let conflicts: Vec<_> = warned
        .iter()
        .filter(|line| line.contains("kept meeting others at the same time"))
        .collect();
    assert_eq!(conflicts.len(), failed.len() - 1, "on {driver:?}: {warned:#?}");
    for line in conflicts {
        assert!(line.contains("kind="), "{line}");
        assert!(!line.contains("RAISE") && !line.contains("CALL"), "{line}");
    }

    let mut done = vec![Outcome::Done; 20];
    done.extend(failed.iter().map(|_| Outcome::Failed));
    assert_eq!(outcomes, done);

    Ok(())
}

/// What the clients got, and what the log keeps.
struct Answered {
    /// The answers to ten rounds of two calls at once that change the same two notes in opposite order.
    changed: Vec<String>,
    /// Each failure a call met every time, its answer and how often its tool ran. Only `missing table` on SQLite,
    /// which has no statement that fails with a conflict.
    failed: Vec<(String, String, usize)>,
    /// The outcomes in the log, in their order.
    outcomes: Vec<Outcome>,
}

async fn call_at_once(app: &Application, driver: Driver) -> laravel::Result<Answered> {
    app.command("migrate --force").await.assert_successful();

    let mut changed = Vec::new();
    for _ in 0..10 {
        let ada = User::named("Ada").await?;
        let one = create!(Note {
            user_id: ada.id,
            body: "one"
        })
        .await?;
        let two = create!(Note {
            user_id: ada.id,
            body: "two"
        })
        .await?;
        let calls = vec![
            (ada.token(&[Area::Notes], Access::ReadWrite).await?, one.id, two.id),
            (ada.token(&[Area::Notes], Access::ReadWrite).await?, two.id, one.id),
        ];

        changed.extend(
            task::map(calls, 2, async |(token, first, second): (String, i64, i64)| {
                let arguments = json!({ "first": first, "second": second });
                Ok::<_, laravel::Error>(call(app, &token, "notes_change_two", arguments).await)
            })
            .await?,
        );
    }

    let failures: &[&str] = match driver {
        Driver::Postgres => &["conflict", "missing table"],
        Driver::MySql | Driver::MariaDb => {
            run("CREATE PROCEDURE meet_a_deadlock() SIGNAL SQLSTATE '40001' SET MYSQL_ERRNO = 1213").await?;
            run("CREATE PROCEDURE wait_for_a_lock_in_vain() SIGNAL SQLSTATE 'HY000' SET MYSQL_ERRNO = 1205").await?;
            run("CREATE PROCEDURE find_a_row_changed() SIGNAL SQLSTATE 'HY000' SET MYSQL_ERRNO = 1020").await?;
            &["conflict", "lock wait", "changed row", "missing table"]
        }
        Driver::Sqlite => &["missing table"],
    };
    let mut failed = Vec::new();
    for failure in failures {
        let (answer, runs) = fail_every_time(app, failure).await?;
        failed.push(((*failure).to_owned(), answer, runs));
    }

    let outcomes = McpAction::query()
        .order_by(McpAction::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|action| action.outcome)
        .collect();

    Ok(Answered {
        changed,
        failed,
        outcomes,
    })
}

/// One call of the tool that fails with `failure` every time: what the client got, and how often the tool ran.
async fn fail_every_time(app: &Application, failure: &str) -> laravel::Result<(String, usize)> {
    let token = User::named("Bob")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    RUNS.store(0, Ordering::SeqCst);
    let answer = call(app, &token, "notes_fail_every_time", json!({ "failure": failure })).await;

    Ok((answer, RUNS.load(Ordering::SeqCst)))
}

/// What the client gets for calling `tool`: the tool's answer or the error's text.
async fn call(app: &Application, token: &str, tool: &str, arguments: Value) -> String {
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let params = json!({ "name": tool, "arguments": arguments, "_meta": meta });
    let answer = app
        .post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/call")
        .header("mcp-name", tool)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params }))
        .await
        .json();

    answer
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .map_or_else(|| answer.to_string(), str::to_owned)
}
