//! What the package tells the application's listeners when what is switched for MCP changes, and when the overview
//! revokes tokens.

mod common;

use common::{Area, User};
use laravel::event::{self, Event};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::events::TokensRevoked;
use laravel_rust_api_tokens::{ApiToken, USER};
use laravel_rust_mcp_access::events::McpSettingsChanged;
use laravel_rust_mcp_access::{Access, AreaState, McpSettings};

fn switches(settings: &McpSettings) -> (bool, AreaState, AreaState) {
    (
        settings.is_enabled(),
        settings.state(Area::Notes),
        settings.state(Area::Admin),
    )
}

fn switched(event: &Event<McpSettingsChanged>) -> [(bool, AreaState, AreaState); 2] {
    [switches(&event.before), switches(&event.after)]
}

#[laravel::test(app = common::create)]
async fn saving_tells_each_real_change_with_before_and_after(_app: Application) -> laravel::Result<()> {
    let events = event::fake();

    let settings = McpSettings::current().await?;
    settings
        .clone()
        .with_state(Area::Notes, AreaState::ReadOnly)
        .save()
        .await?;
    McpSettings::current().await?.with_enabled(false).save().await?;
    McpSettings::current().await?.with_enabled(false).save().await?;
    McpSettings::current()
        .await?
        .with_enabled(true)
        .with_state(Area::Notes, AreaState::On)
        .save()
        .await?;

    let changes: Vec<_> = events.dispatched::<McpSettingsChanged>().iter().map(switched).collect();
    assert_eq!(
        changes,
        [
            [
                (true, AreaState::On, AreaState::On),
                (true, AreaState::ReadOnly, AreaState::On)
            ],
            [
                (true, AreaState::ReadOnly, AreaState::On),
                (false, AreaState::ReadOnly, AreaState::On)
            ],
            [
                (false, AreaState::ReadOnly, AreaState::On),
                (true, AreaState::On, AreaState::On)
            ],
        ]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_settings_page_and_the_commands_tell_their_changes(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let events = event::fake();

    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({ "enabled": true, "areas": { "admin": "off" } }))
        .await
        .assert_ok();
    app.command("mcp-access:disable").await.assert_successful();
    app.command("mcp-access:disable").await.assert_successful();
    app.command("mcp-access:enable").await.assert_successful();

    let changes: Vec<_> = events.dispatched::<McpSettingsChanged>().iter().map(switched).collect();
    assert_eq!(
        changes,
        [
            [
                (true, AreaState::On, AreaState::On),
                (true, AreaState::On, AreaState::Off)
            ],
            [
                (true, AreaState::On, AreaState::Off),
                (false, AreaState::On, AreaState::Off)
            ],
            [
                (false, AreaState::On, AreaState::Off),
                (true, AreaState::On, AreaState::Off)
            ],
        ]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_overview_tells_each_token_it_revokes(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    for _ in 0..3 {
        ada.token(&[Area::Notes], Access::ReadWrite).await?;
    }
    let ids: Vec<i64> = ApiToken::query()
        .order_by(ApiToken::id.asc())
        .pluck(ApiToken::id)
        .await?;
    let events = event::fake();

    app.delete(format!("/oversight/mcp/tokens/{}", ids[0]))
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_no_content();
    app.delete(format!("/oversight/mcp/holders/user/{}/tokens", ada.id))
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_no_content();

    let revoked: Vec<(String, i64, Vec<i64>)> = events
        .dispatched::<TokensRevoked>()
        .iter()
        .map(|event| {
            let ids = event.tokens.iter().map(|token| token.id).collect();
            (event.holder_type.clone(), event.holder_id, ids)
        })
        .collect();
    assert_eq!(
        revoked,
        [
            (USER.to_owned(), ada.id, vec![ids[0]]),
            (USER.to_owned(), ada.id, vec![ids[1], ids[2]]),
        ],
        "one event for the single token, one naming both of the rest"
    );

    Ok(())
}

// On the database store, as an application keeps its switches: the memory store of the tests isn't rolled back.
fn refusing() -> Application {
    common::configure()
        .with_envs([("FEATURE_STORE", "database")])
        .with_events(|events, _| {
            events.listen_at_dispatch(async |_: Event<McpSettingsChanged>| -> laravel::Result<()> {
                Err(laravel::abort_with(500, "the listener refuses"))
            });
        })
        .create()
}

// The settings are read through a new request each time: the feature store keeps what it wrote for the rest of the
// request it wrote it in, even when the transaction is rolled back.
async fn is_enabled(app: &Application, admin: &User) -> bool {
    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(admin)
        .await
        .assert_ok()
        .json()["enabled"]
        == json!(true)
}

#[laravel::test(app = refusing)]
async fn a_listener_in_the_transaction_that_fails_undoes_the_change(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    app.command("mcp-access:disable").await.assert_failed();
    assert!(is_enabled(&app, &ada).await);

    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({ "enabled": false }))
        .await
        .assert_server_error();
    assert!(is_enabled(&app, &ada).await);

    Ok(())
}
