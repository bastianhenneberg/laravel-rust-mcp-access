//! Changes at the same moment as something else, each request on a connection of its own, in a transaction that
//! commits. SQLite writes one transaction at a time, so nothing waits for a row there.

#[expect(
    dead_code,
    reason = "this binary builds the application on a database of its own and needs few of the shared helpers"
)]
mod common;
mod own_database;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::{Area, User};
use laravel::axum::http::Method;
use laravel::db::{self, Driver};
use laravel::event::{self, Event};
use laravel::foundation::ApplicationBuilder;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_mcp_access::events::McpSettingsChanged;
use laravel_rust_mcp_access::{Access, AreaState, McpAction, McpSettings};
use own_database::{run, until_waiting};
use serde_json::Value;

/// The application at `DATABASE_URL`, which only makes and drops the tests' databases.
fn beside_the_test_database() -> Application {
    common::configure_without_database(|provider| provider, common::api_tokens()).create()
}

/// Runs `test` with the application on a database of its own, whose name begins with `prefix`.
async fn on_own_database(
    prefix: &str,
    test: impl AsyncFnOnce(&Application) -> laravel::Result<()>,
) -> laravel::Result<()> {
    configured_on_own_database(prefix, |application| application, test).await
}

/// Runs `test` as [`on_own_database`] does, with the application as `configure` leaves it.
#[expect(clippy::print_stderr, reason = "a test that runs nothing on this database says so")]
async fn configured_on_own_database(
    prefix: &str,
    configure: impl FnOnce(ApplicationBuilder) -> ApplicationBuilder,
    test: impl AsyncFnOnce(&Application) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let driver = db::default_connection()?.driver();
    if driver == Driver::Sqlite {
        eprintln!("skipped on SQLite: one transaction writes at a time there, so nothing waits for a row");
        return Ok(());
    }
    own_database::drop_those_runs_left(driver, prefix).await?;
    own_database::make(driver, prefix).await?;

    let app = configure(
        common::configure_without_database(
            |provider| provider.administered_by(common::Overseers::default()),
            common::api_tokens(),
        )
        .with_env("DATABASE_URL", own_database::url(prefix))
        .with_env("CACHE_STORE", "memory")
        .with_env("FEATURE_STORE", "database"),
    )
    .create();
    let tested = app
        .scope(async || {
            app.command("migrate --force").await.assert_successful();
            test(&app).await
        })
        .await;
    drop(app);
    own_database::drop(driver, prefix).await?;

    tested
}

/// An administrator, and Ada with one token.
async fn an_administrator_and_a_token() -> laravel::Result<(User, User, ApiToken)> {
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;
    let ada = User::named("Ada").await?;
    ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let token = ApiToken::query().first_or_fail().await?;

    Ok((olga, ada, token))
}

async fn delete(app: &Application, path: &str, admin: &User) -> TestResponse {
    app.delete(path)
        .header("accept", "application/json")
        .acting_as(admin)
        .await
}

/// What the application noted of the revocations.
async fn noted() -> laravel::Result<Vec<Value>> {
    let actions = McpAction::query().get().await?;

    Ok(actions.into_iter().map(|action| action.arguments.0).collect())
}

/// Revokes at `path` twice at once, both waiting for the token's row before either gets it: noted once.
async fn revoked_twice_at_once(app: &Application, all: bool, expected: Value) -> laravel::Result<()> {
    let (olga, ada, token) = an_administrator_and_a_token().await?;
    let path = if all {
        format!("/oversight/mcp/holders/user/{}/tokens", ada.id)
    } else {
        format!("/oversight/mcp/tokens/{}", token.id)
    };

    let held = db::transaction(async |_| {
        ApiToken::query().lock_for_update().find(token.id).await?;
        until_waiting(2).await
    });
    let (held, one, other) =
        Box::pin(async { laravel::task::join!(held, delete(app, &path, &olga), delete(app, &path, &olga)) }).await;

    held?;
    one.assert_no_content();
    other.assert_no_content();
    assert_eq!(ApiToken::query().count().await?, 0);
    assert_eq!(noted().await?, [expected]);

    Ok(())
}

#[laravel::test(app = beside_the_test_database)]
async fn a_token_revoked_twice_at_once_is_noted_once(_app: Application) -> laravel::Result<()> {
    on_own_database("mcp_access_revoked_twice_", async |app| {
        revoked_twice_at_once(app, false, json!({ "name": "Laptop" })).await
    })
    .await
}

#[laravel::test(app = beside_the_test_database)]
async fn a_holders_tokens_revoked_twice_at_once_are_noted_once(_app: Application) -> laravel::Result<()> {
    on_own_database("mcp_access_all_revoked_twice_", async |app| {
        revoked_twice_at_once(app, true, json!({ "count": 1 })).await
    })
    .await
}

#[laravel::test(app = beside_the_test_database)]
async fn whether_they_may_revoke_is_asked_once_the_token_is_theirs_to_change(_app: Application) -> laravel::Result<()> {
    on_own_database("mcp_access_may_revoke_", async |app| {
        let (olga, mut ada, token) = an_administrator_and_a_token().await?;
        let one = format!("/oversight/mcp/tokens/{}", token.id);
        let all = format!("/oversight/mcp/holders/user/{}/tokens", ada.id);

        // Ada becomes an administrator, whose tokens Olga may not revoke, while both requests wait.
        let promoted = db::transaction(async |_| {
            ApiToken::query().lock_for_update().find(token.id).await?;
            until_waiting(2).await?;
            update!(ada { is_admin: true }).await
        });
        let (promoted, one, all) =
            Box::pin(async { laravel::task::join!(promoted, delete(app, &one, &olga), delete(app, &all, &olga)) })
                .await;

        promoted?;
        one.assert_status(403);
        all.assert_status(403);
        assert!(ApiToken::query().find(token.id).await?.is_some());
        assert_eq!(noted().await?, Vec::<Value>::new());

        Ok(())
    })
    .await
}

/// Another build, which declares the area `billing`, switches it off while this one's settings page saves.
#[laravel::test(app = beside_the_test_database)]
async fn saving_the_settings_keeps_what_another_build_stored_meanwhile(_app: Application) -> laravel::Result<()> {
    on_own_database("mcp_access_settings_", async |app| {
        let (olga, ..) = an_administrator_and_a_token().await?;
        McpSettings::current()
            .await?
            .with_state(Area::Admin, AreaState::ReadOnly)
            .save()
            .await?;
        let holds = AtomicBool::new(false);

        let theirs = db::transaction(async |_| {
            db::table("features")
                .filter(db::col("name").eq("mcp-access_changing"))
                .update(db::values! { value: "true" })
                .await?;
            holds.store(true, Ordering::SeqCst);
            until_waiting(1).await?;
            db::table("features")
                .filter(db::col("name").eq("mcp-access_areas"))
                .update(db::values! { value: r#"{"billing":"off"}"# })
                .await
        });
        let ours = async {
            while !holds.load(Ordering::SeqCst) {
                laravel::task::sleep(20.milliseconds()).await;
            }
            app.put("/admin/mcp/settings")
                .header("accept", "application/json")
                .acting_as(&olga)
                .json(json!({ "enabled": true, "areas": { "notes": "read_only" } }))
                .await
        };
        let (theirs, ours) = Box::pin(async { laravel::task::join!(theirs, ours) }).await;

        theirs?;
        ours.assert_ok();
        let stored = db::table("features")
            .filter(db::col("name").eq("mcp-access_areas"))
            .value::<String>("value")
            .await?
            .unwrap_or_default();
        let stored: Value = serde_json::from_str(&stored)?;
        assert_eq!(stored, json!({ "billing": "off", "notes": "read_only" }));

        Ok(())
    })
    .await
}

/// Switches MCP off in a transaction that ends only once `on` waits, which switches it on again: what the events of the
/// two say, from `is_enabled` before to `is_enabled` after.
async fn switched_off_and_on_at_once(on: impl Future<Output = ()>) -> laravel::Result<Vec<(bool, bool)>> {
    McpSettings::current().await?.with_enabled(true).save().await?;
    let events = event::fake();
    let holds = AtomicBool::new(false);

    let off = db::transaction(async |_| {
        McpSettings::current().await?.with_enabled(false).save().await?;
        holds.store(true, Ordering::SeqCst);
        until_waiting(1).await
    });
    let on = async {
        while !holds.load(Ordering::SeqCst) {
            laravel::task::sleep(20.milliseconds()).await;
        }
        on.await;
    };
    let (off, ()) = Box::pin(async { laravel::task::join!(off, on) }).await;
    off?;

    Ok(events
        .dispatched::<McpSettingsChanged>()
        .iter()
        .map(|event| (event.before.is_enabled(), event.after.is_enabled()))
        .collect())
}

#[laravel::test(app = beside_the_test_database)]
async fn switching_on_while_another_switches_off_is_told_as_the_change_it_is(_app: Application) -> laravel::Result<()> {
    on_own_database("mcp_access_switched_", async |app| {
        let (olga, ..) = an_administrator_and_a_token().await?;

        let on_the_page = switched_off_and_on_at_once(async {
            app.put("/admin/mcp/settings")
                .header("accept", "application/json")
                .acting_as(&olga)
                .json(json!({ "enabled": true, "areas": {} }))
                .await
                .assert_ok();
        })
        .await?;
        let in_the_console = switched_off_and_on_at_once(async {
            app.command("mcp-access:enable").await.assert_successful();
        })
        .await?;

        assert_eq!(on_the_page, [(true, false), (false, true)]);
        assert_eq!(in_the_console, [(true, false), (false, true)]);

        Ok(())
    })
    .await
}

/// One administrator closes an area, and before that is committed another one, whose page still shows it on, limits it
/// to reading: compared with what it was before, that would open it again.
#[laravel::test(app = beside_the_test_database)]
async fn a_switch_is_compared_with_what_another_change_leaves(_app: Application) -> laravel::Result<()> {
    on_own_database("mcp_access_moved_", async |app| {
        let (olga, ..) = an_administrator_and_a_token().await?;
        McpSettings::current().await?.save().await?;
        let holds = AtomicBool::new(false);

        let closed = db::transaction(async |_| {
            McpSettings::current()
                .await?
                .with_state(Area::Notes, AreaState::Off)
                .save()
                .await?;
            holds.store(true, Ordering::SeqCst);
            until_waiting(1).await
        });
        let limited = async {
            while !holds.load(Ordering::SeqCst) {
                laravel::task::sleep(20.milliseconds()).await;
            }
            app.patch("/admin/mcp/settings")
                .header("accept", "application/json")
                .acting_as(&olga)
                .json(json!({ "areas": { "notes": "read_only" }, "areas_seen": { "notes": "on" } }))
                .await
        };
        let (closed, limited) = Box::pin(async { laravel::task::join!(closed, limited) }).await;

        closed?;
        limited.assert_conflict();
        app.get("/admin/mcp/settings")
            .header("accept", "application/json")
            .acting_as(&olga)
            .await
            .assert_json_path("areas.0.state", "off");

        Ok(())
    })
    .await
}

/// One administrator switches MCP off, and before that is committed another one saves their page, which still shows it
/// on: nothing to confirm by what they saw, but it would switch MCP on again.
#[laravel::test(app = beside_the_test_database)]
async fn whether_a_change_opens_something_is_asked_once_the_other_change_is_stored(
    _app: Application,
) -> laravel::Result<()> {
    on_own_database("mcp_access_confirm_", async |app| {
        let mut cautious = User::named("Cautious").await?;
        update!(cautious { is_admin: true }).await?;

        for method in [Method::PUT, Method::PATCH] {
            let told = switched_off_and_on_at_once(async {
                app.request(method, "/admin/mcp/settings")
                    .header("accept", "application/json")
                    .acting_as(&cautious)
                    .json(json!({ "enabled": true }))
                    .await
                    .assert_status(423);
            })
            .await?;

            assert_eq!(told, [(true, false)]);
            assert!(!app.scope(async || McpSettings::current().await).await?.is_enabled());
        }

        Ok(())
    })
    .await
}

/// Lets the database end the transaction as it does for another one: a serialization failure on PostgreSQL, a deadlock
/// on MySQL and MariaDB.
async fn meet_a_conflict() -> laravel::Result<()> {
    run(if db::default_connection()?.driver() == Driver::Postgres {
        "DO $$ BEGIN RAISE EXCEPTION 'could not serialize access' USING ERRCODE = '40001'; END $$"
    } else {
        "CALL meet_a_deadlock()"
    })
    .await
}

/// Switches MCP off where the database ends the first attempt after it wrote the switch, as an audit log's listener
/// meets it: the changes the listener was told, one for each attempt.
async fn told_when_the_first_attempt_is_ended(prefix: &str, feature_store: &'static str) -> laravel::Result<()> {
    let told = Arc::new(Mutex::new(Vec::new()));
    let hears = Arc::clone(&told);
    let configure = |application: ApplicationBuilder| {
        application
            .with_env("FEATURE_STORE", feature_store)
            .with_events(move |events, _| {
                events.listen_at_dispatch(move |event: Event<McpSettingsChanged>| {
                    let hears = Arc::clone(&hears);
                    async move {
                        let attempts = {
                            let mut told = hears.lock().expect("no test panicked with it");
                            told.push((event.before.is_enabled(), event.after.is_enabled()));
                            told.len()
                        };
                        if attempts == 1 { meet_a_conflict().await } else { Ok(()) }
                    }
                });
            })
    };

    configured_on_own_database(prefix, configure, async |app| {
        if db::default_connection()?.driver() != Driver::Postgres {
            run("CREATE PROCEDURE meet_a_deadlock() SIGNAL SQLSTATE '40001' SET MYSQL_ERRNO = 1213").await?;
        }
        app.command("mcp-access:disable").await.assert_successful();

        assert_eq!(
            *told.lock().expect("no test panicked with it"),
            [(true, false), (true, false)]
        );
        assert!(!McpSettings::current().await?.is_enabled());

        Ok(())
    })
    .await
}

#[laravel::test(app = beside_the_test_database)]
async fn a_change_that_runs_again_after_a_conflict_is_still_told(_app: Application) -> laravel::Result<()> {
    told_when_the_first_attempt_is_ended("mcp_access_again_", "database").await
}

/// The memory store, as any outside the database, keeps what the first attempt wrote.
#[laravel::test(app = beside_the_test_database)]
async fn a_change_that_runs_again_is_told_with_the_switches_outside_the_database(
    _app: Application,
) -> laravel::Result<()> {
    told_when_the_first_attempt_is_ended("mcp_access_again_outside_", "memory").await
}
