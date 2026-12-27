//! Agents' calls at an entrance at the same moment that hold each other up, each request on a connection of its own:
//! two calls change the same two notes in opposite order, the database ends one of them, and the entrance runs it
//! again. The tool suggests on the first attempt of each call and not on the next, so the log shows what the last
//! attempt did. And a call past the entrance's time limit, on a database whose transactions commit, leaves nothing
//! behind.
//!
//! Its own binary on databases of its own, as `conflicts.rs`.

#[expect(dead_code, reason = "this binary needs few of the shared helpers")]
mod common;
#[expect(dead_code, reason = "nothing here has to wait until a statement waits for a lock")]
mod own_database;

use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Area, Note, User};
use laravel::db::{self, Driver};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Called, Effect, McpAction, McpRequest, Origin, Outcome, Tool, schema};
use serde_json::{Map, Value};

/// The beginning of the names of the test's own databases.
const PREFIX: &str = "mcp_access_entrance_conflicts_";

/// Changes the note `first` and then the note `second`, suggesting on the first attempt of each call: where the
/// database locks rows, it changes `second` only once the other call holds it, so the two calls of a pair hold each
/// other up.
struct SuggestTwoNotes;

/// How often [`SuggestTwoNotes`] ran, again runs included.
static CHANGES: AtomicUsize = AtomicUsize::new(0);
/// The first notes of the calls that changed theirs.
static HELD: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());
/// The calls (by their first note) that ran once already.
static TRIED: Mutex<Option<HashSet<i64>>> = Mutex::new(None);

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
struct TwoNotes {
    first: i64,
    second: i64,
}

impl Tool<User> for SuggestTwoNotes {
    fn name(&self) -> &'static str {
        "notes_suggest_two"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &User) -> String {
        "Changes two notes, suggesting on the first attempt.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        schema::<TwoNotes>()
    }

    fn call<'a>(&'a self, _: &'a User, arguments: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            CHANGES.fetch_add(1, Ordering::SeqCst);
            let notes: TwoNotes = serde_json::from_value(arguments)?;
            let first_attempt = TRIED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_or_insert_with(HashSet::new)
                .insert(notes.first);
            if first_attempt {
                request.mark_as_suggested();
            }
            let mut first = Note::find_or_fail(notes.first).await?;
            let mut second = Note::find_or_fail(notes.second).await?;

            update!(first { body: "changed" }).await?;
            if db::default_connection()?.driver() != Driver::Sqlite {
                HELD.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(notes.first);
                for _ in 0..1000 {
                    if HELD
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .contains(&notes.second)
                    {
                        break;
                    }
                    task::sleep(Duration::from_millis(10)).await;
                }
            }
            update!(second { body: "changed" }).await?;

            Ok(json!({ "changed": [notes.first, notes.second] }))
        })
    }
}

/// The tools of the entrance at `/racers/mcp` in this binary.
fn racing() -> Vec<Arc<dyn Tool<User>>> {
    vec![Arc::new(SuggestTwoNotes)]
}

/// The application at `DATABASE_URL`, which only makes and drops the test's databases.
fn beside_the_test_database() -> Application {
    common::configure_without_database(|provider| provider, common::api_tokens()).create()
}

/// The application on the test's database, each request on a connection of its own.
fn on_the_test_database() -> Application {
    common::configure_without_database(|provider| provider, common::api_tokens())
        .with_env("DATABASE_URL", own_database::url(PREFIX))
        .with_env("CACHE_STORE", "memory")
        .create()
}

#[laravel::test(app = beside_the_test_database)]
#[expect(clippy::print_stderr, reason = "a test that runs nothing on this database says so")]
async fn agents_that_hold_each_other_up_are_logged_by_their_last_attempt(_app: Application) -> laravel::Result<()> {
    let _ = common::RACERS_TOOLS.set(racing);
    let driver = db::default_connection()?.driver();
    if driver == Driver::Sqlite {
        eprintln!("skipped on SQLite: one transaction writes at a time there, so nothing waits for a row");
        return Ok(());
    }
    own_database::drop_those_runs_left(driver, PREFIX).await?;
    own_database::make(driver, PREFIX).await?;

    let app = on_the_test_database();
    let result = app.scope(async || race(&app).await).await;
    drop(app);
    own_database::drop(driver, PREFIX).await?;
    let (answers, logged) = result?;

    assert_eq!(answers.len(), 20);
    assert!(
        answers.iter().all(|answer| answer.starts_with(r#"{"changed""#)),
        "on {driver:?}: {answers:#?}"
    );
    // Each pair: one call ran once (suggested), the other ran again after the conflict (done, as its last attempt).
    assert_eq!(CHANGES.load(Ordering::SeqCst), 30, "on {driver:?}");
    let suggested = logged
        .iter()
        .filter(|(outcome, _)| *outcome == Outcome::Suggested)
        .count();
    let done = logged.iter().filter(|(outcome, _)| *outcome == Outcome::Done).count();
    assert_eq!((suggested, done), (10, 10), "on {driver:?}: {logged:?}");
    assert!(
        logged.iter().all(|(_, origin)| matches!(origin, Origin::Agent { principal, session: Some(session) } if principal == "job:1" && session.starts_with('s'))),
        "{logged:?}"
    );

    Ok(())
}

async fn race(app: &Application) -> laravel::Result<(Vec<String>, Vec<(Outcome, Origin)>)> {
    app.command("migrate --force").await.assert_successful();
    User::named("Ada").await?;

    let mut answers = Vec::new();
    for round in 0..10 {
        let ada = User::query().first().await?.or_abort(404)?;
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
            (format!("s{round}a"), one.id, two.id),
            (format!("s{round}b"), two.id, one.id),
        ];
        answers.extend(
            task::map(calls, 2, async |(session, first, second): (String, i64, i64)| {
                let answer = app
                    .post("/racers/mcp")
                    .header("x-agent", format!("Ada;job:1;{session};rw"))
                    .header("mcp-protocol-version", "2025-06-18")
                    .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                        "params": { "name": "notes_suggest_two", "arguments": { "first": first, "second": second } } }))
                    .await
                    .json();
                Ok::<_, laravel::Error>(
                    answer
                        .pointer("/result/content/0/text")
                        .and_then(Value::as_str)
                        .map_or_else(|| answer.to_string(), str::to_owned),
                )
            })
            .await?,
        );
    }

    let logged = McpAction::query()
        .order_by(McpAction::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|action| (action.outcome, action.origin()))
        .collect();

    Ok((answers, logged))
}

const SLOW_PREFIX: &str = "mcp_access_entrance_slow_";

/// The application on the database of the test of the time limit.
fn slow_on_its_own_database() -> Application {
    common::configure_without_database(|provider| provider, common::api_tokens())
        .with_env("DATABASE_URL", own_database::url(SLOW_PREFIX))
        .with_env("CACHE_STORE", "memory")
        .create()
}

/// On a database whose transactions commit: a call past the time limit leaves no note and no lock behind.
#[laravel::test(app = beside_the_test_database)]
#[expect(clippy::print_stderr, reason = "a test that runs nothing on this database says so")]
async fn a_call_past_the_time_limit_rolls_back_for_real(_app: Application) -> laravel::Result<()> {
    let driver = db::default_connection()?.driver();
    if driver == Driver::Sqlite {
        eprintln!("skipped on SQLite: one transaction writes at a time there, so nothing waits for a row");
        return Ok(());
    }
    own_database::drop_those_runs_left(driver, SLOW_PREFIX).await?;
    own_database::make(driver, SLOW_PREFIX).await?;

    let app = slow_on_its_own_database();
    let result = app
        .scope(async || {
            app.command("migrate --force").await.assert_successful();
            User::named("Ada").await?;
            let answer = app
                .post("/hasty/mcp")
                .header("x-agent", "Ada;job:42;support;rw")
                .header("mcp-protocol-version", "2025-06-18")
                .json(json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call",
                    "params": { "name": "notes_add_slowly", "arguments": { "body": "Milk" } } }))
                .await;
            let status = answer.status();
            let text = answer.text();
            task::sleep(Duration::from_millis(500)).await;
            let notes = Note::query().count().await?;
            let logged = McpAction::query().count().await?;
            // The note table isn't held by the dropped transaction.
            let after = task::timeout(
                Duration::from_secs(5),
                create!(Note {
                    user_id: 1,
                    body: "after"
                }),
            )
            .await;
            Ok::<_, laravel::Error>((status, text, notes, logged, after.is_ok()))
        })
        .await;
    drop(app);
    own_database::drop(driver, SLOW_PREFIX).await?;
    let (status, text, notes, logged, written_after) = result?;

    assert_eq!(status, 200, "{text}");
    assert!(text.contains("took_too_long"), "{text}");
    assert_eq!((notes, logged), (0, 0), "on {driver:?}");
    assert!(written_after, "on {driver:?}");

    Ok(())
}
