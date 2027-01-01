//! The settings for whoever looks after MCP: the switch for the whole installation and the state of each area.

mod common;

use common::{Area, User};
use laravel::axum::http::Method;
use laravel::db::Driver;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::events::McpSettingsChanged;
use laravel_rust_mcp_access::{Access, AreaState, McpSettings, SETTINGS_CHANGED, menu};

async fn admin() -> laravel::Result<User> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    Ok(ada)
}

#[laravel::test(app = common::create)]
async fn only_whom_the_application_lets_switch_finds_the_settings(app: Application) -> laravel::Result<()> {
    let bob = User::named("Bob").await?;

    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&bob)
        .await
        .assert_not_found();
    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&bob)
        .json(json!({ "enabled": false }))
        .await
        .assert_not_found();
    app.patch("/admin/mcp/settings")
        .header("accept", "application/json")
        .json(json!({ "enabled": false }))
        .await
        .assert_unauthorized();
    app.patch("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&bob)
        .json(json!({ "enabled": false }))
        .await
        .assert_not_found();

    assert!(McpSettings::current().await?.is_enabled());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_switches_are_read_as_json(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;

    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_ok()
        .assert_json(json!({
            "enabled": true,
            "areas": [
                { "name": "notes", "label": "Notes", "state": "on" },
                { "name": "admin", "label": "Administration", "state": "on" },
            ],
        }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn switching_stores_only_what_differs_from_on_for_areas_that_exist(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;

    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({
            "enabled": false,
            "areas": { "notes": "read_only", "admin": "on", "gone": "off" },
        }))
        .await
        .assert_ok()
        .assert_json_path("enabled", false)
        .assert_json_path("areas.0.state", "read_only");

    let stored = McpSettings::current().await?;
    assert!(!stored.is_enabled());
    assert_eq!(serde_json::to_value(&stored)?["areas"], json!({ "notes": "read_only" }));

    Ok(())
}

/// Sends `body` to move single switches, as whoever has had the page open for a while.
async fn patch(app: &Application, admin: &User, body: serde_json::Value) -> laravel::testing::TestResponse {
    app.patch("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(admin)
        .json(body)
        .await
}

/// What another administrator switches after the page was opened, each in a request of their own.
async fn meanwhile(app: &Application, admin: &User, body: serde_json::Value) {
    patch(app, admin, body).await.assert_ok();
}

#[laravel::test(app = stored_in_the_database)]
async fn moving_one_switch_leaves_what_someone_else_switched_off_meanwhile(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;

    // Ada's page shows MCP and every area on, when Olga switches MCP and the administration off.
    meanwhile(&app, &olga, json!({ "enabled": false, "areas": { "admin": "off" } })).await;
    patch(
        &app,
        &ada,
        json!({ "areas": { "notes": "read_only" }, "areas_seen": { "notes": "on" } }),
    )
    .await
    .assert_ok()
    .assert_json_path("enabled", false)
    .assert_json_path("areas.0.state", "read_only")
    .assert_json_path("areas.1.state", "off");

    // And MCP moves without the areas.
    patch(&app, &ada, json!({ "enabled": true, "enabled_seen": false }))
        .await
        .assert_ok()
        .assert_json_path("enabled", true)
        .assert_json_path("areas.0.state", "read_only")
        .assert_json_path("areas.1.state", "off");

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn a_switch_sent_as_it_was_seen_stays_as_someone_else_left_it(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    meanwhile(&app, &ada, json!({ "enabled": false, "areas": { "admin": "off" } })).await;

    // A client that sends the whole form, of which only the notes were touched.
    patch(
        &app,
        &ada,
        json!({
            "enabled": true,
            "enabled_seen": true,
            "areas": { "notes": "off", "admin": "on" },
            "areas_seen": { "notes": "on", "admin": "on" },
        }),
    )
    .await
    .assert_ok()
    .assert_json_path("enabled", false)
    .assert_json_path("areas.0.state", "off")
    .assert_json_path("areas.1.state", "off");

    // Without the state seen, the state sent is the one meant.
    patch(&app, &ada, json!({ "enabled": true, "areas": { "admin": "on" } }))
        .await
        .assert_ok()
        .assert_json_path("enabled", true)
        .assert_json_path("areas.0.state", "off")
        .assert_json_path("areas.1.state", "on");

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn an_area_someone_else_moved_meanwhile_is_not_overwritten(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    meanwhile(&app, &ada, json!({ "areas": { "notes": "off" } })).await;

    // Reading only was less than Ada saw, but is more than there is by now.
    let limited = json!({
        "enabled": false,
        "areas": { "notes": "read_only" },
        "areas_seen": { "notes": "on" },
    });
    patch(&app, &ada, limited)
        .await
        .assert_conflict()
        .assert_json_path("message", SETTINGS_CHANGED);
    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_json_path("enabled", true)
        .assert_json_path("areas.0.state", "off");

    // Someone else who did the same leaves nothing to refuse.
    patch(
        &app,
        &ada,
        json!({ "areas": { "notes": "off" }, "areas_seen": { "notes": "on" } }),
    )
    .await
    .assert_ok()
    .assert_json_path("areas.0.state", "off");

    Ok(())
}

/// The administrator whom the application asks to confirm before they open anything.
async fn cautious() -> laravel::Result<User> {
    let mut cautious = User::named("Cautious").await?;
    update!(cautious { is_admin: true }).await?;

    Ok(cautious)
}

/// Sends `body` with `method`, as the cautious administrator after they confirmed.
async fn confirmed(app: &Application, admin: &User, method: Method, body: serde_json::Value) {
    app.request(method, "/admin/mcp/settings")
        .header("accept", "application/json")
        .header("x-confirmed", "yes")
        .acting_as(admin)
        .json(body)
        .await
        .assert_ok();
}

// Each change starts from the switches in the first column, and opens something or doesn't. With `PUT`, an area the
// request leaves out is on.
#[laravel::test(app = stored_in_the_database)]
async fn opening_asks_to_confirm_first_and_closing_never_does(app: Application) -> laravel::Result<()> {
    let cautious = cautious().await?;
    let open = json!({ "enabled": true, "areas": {} });
    let limited = json!({ "enabled": true, "areas": { "notes": "read_only", "admin": "off" } });
    let off = json!({ "enabled": false, "areas": { "notes": "off" } });
    let put = Method::PUT;
    let patch = Method::PATCH;

    for (before, method, change, opens) in [
        (&open, &patch, json!({ "enabled": false }), false),
        (
            &open,
            &patch,
            json!({ "areas": { "notes": "read_only", "admin": "off" } }),
            false,
        ),
        (&open, &put, limited.clone(), false),
        (&open, &put, off.clone(), false),
        (&open, &put, open.clone(), false),
        (&limited, &patch, json!({ "areas": { "notes": "off" } }), false),
        (&limited, &patch, json!({ "areas": { "notes": "on" } }), true),
        (&limited, &patch, json!({ "areas": { "admin": "read_only" } }), true),
        (&limited, &patch, json!({ "areas": { "admin": "on" } }), true),
        // Closing something else with it is no reason to open without asking.
        (
            &limited,
            &patch,
            json!({ "enabled": false, "areas": { "admin": "read_only" } }),
            true,
        ),
        (&limited, &put, limited.clone(), false),
        (
            &limited,
            &put,
            json!({ "enabled": true, "areas": { "admin": "off" } }),
            true,
        ),
        (&limited, &put, open.clone(), true),
        (&off, &patch, json!({ "enabled": true }), true),
        // Sent as it was seen, it isn't moved.
        (&off, &patch, json!({ "enabled": true, "enabled_seen": true }), false),
        // An area counts while MCP is off, too: whoever switches MCP back on may not look.
        (&off, &patch, json!({ "areas": { "notes": "on" } }), true),
        (&off, &put, json!({ "enabled": false }), true),
        (
            &off,
            &put,
            json!({ "enabled": true, "areas": { "notes": "off" } }),
            true,
        ),
    ] {
        confirmed(&app, &cautious, Method::PUT, before.clone()).await;
        let stored = McpSettings::current().await?;
        let events = laravel::event::fake();

        let answer = app
            .request(method.clone(), "/admin/mcp/settings")
            .header("accept", "application/json")
            .acting_as(&cautious)
            .json(change.clone())
            .await;

        let case = format!("{method} {change} on {before}");
        if opens {
            assert_eq!(answer.status(), 423, "{case}");
            answer.assert_json_path("message", common::CONFIRM_FIRST);
            assert_eq!(McpSettings::current().await?, stored, "{case}");
            assert!(events.dispatched::<McpSettingsChanged>().is_empty(), "{case}");
            drop(events);
            confirmed(&app, &cautious, method.clone(), change).await;
        } else {
            assert_eq!(answer.status(), 200, "{case}");
        }
    }

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn opening_an_area_whose_state_cant_be_read_asks_to_confirm_first(app: Application) -> laravel::Result<()> {
    let cautious = cautious().await?;
    McpSettings::current().await?.save().await?;
    store_areas("kaputt").await?;

    patch(&app, &cautious, json!({ "areas": { "notes": "on" } }))
        .await
        .assert_status(423);
    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&cautious)
        .json(json!({ "enabled": true }))
        .await
        .assert_status(423);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_console_opens_mcp_without_asking_anyone(app: Application) -> laravel::Result<()> {
    app.command("mcp-access:disable").await.assert_successful();
    app.command("mcp-access:enable").await.assert_successful();

    assert!(McpSettings::current().await?.is_enabled());

    Ok(())
}

fn in_german() -> Application {
    common::configure().with_envs([("APP_LOCALE", "de")]).create()
}

#[laravel::test(app = in_german)]
async fn the_refusal_of_a_switch_moved_meanwhile_is_told_in_german(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    meanwhile(&app, &ada, json!({ "areas": { "notes": "off" } })).await;

    patch(
        &app,
        &ada,
        json!({ "areas": { "notes": "read_only" }, "areas_seen": { "notes": "on" } }),
    )
    .await
    .assert_conflict()
    .assert_json_path(
        "message",
        "Jemand anderes hat diese Einstellung inzwischen geändert. Es wurde nichts gespeichert.",
    );

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn moving_switches_refuses_and_ignores_what_no_area_has(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    McpSettings::current().await?.save().await?;
    store_areas(r#"{"retired":"off"}"#).await?;

    patch(&app, &ada, json!({ "enabled": null, "areas": { "notes": "half" } }))
        .await
        .assert_unprocessable();
    patch(
        &app,
        &ada,
        json!({ "areas": { "admin": "read_only", "retired": "on", "gone": "off" } }),
    )
    .await
    .assert_ok();

    let stored: serde_json::Value = serde_json::from_str(&stored_areas().await?.unwrap_or_default())?;
    assert_eq!(stored, json!({ "admin": "read_only", "retired": "off" }));

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn moving_one_switch_opens_no_area_whose_state_cant_be_read(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    McpSettings::current().await?.save().await?;
    // The switch for MCP alone leaves the areas as they are stored, a state this version doesn't know included.
    store_areas(r#"{"notes":"aus"}"#).await?;
    patch(&app, &ada, json!({ "enabled": false })).await.assert_ok();
    assert_eq!(stored_areas().await?.as_deref(), Some(r#"{"notes":"aus"}"#));

    store_areas("kaputt").await?;
    patch(&app, &ada, json!({ "enabled": true }))
        .await
        .assert_ok()
        .assert_json_path("areas.0.state", "off")
        .assert_json_path("areas.1.state", "off");
    patch(
        &app,
        &ada,
        json!({ "areas": { "notes": "on" }, "areas_seen": { "notes": "off" } }),
    )
    .await
    .assert_ok()
    .assert_json_path("areas.0.state", "on")
    .assert_json_path("areas.1.state", "off");

    Ok(())
}

// An area another build of the application declares, such as one of a module this build leaves out, keeps its stored
// state when this build saves the switches: the page shows only this build's areas, and a later build with the area
// would otherwise read it as on, opening what the administrator had closed.
#[laravel::test(app = stored_in_the_database)]
async fn saving_keeps_the_state_of_an_area_this_build_does_not_declare(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    McpSettings::current().await?.save().await?;
    store_areas(r#"{"notes":"read_only","retired":"off"}"#).await?;

    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({ "enabled": true, "areas": { "notes": "on", "admin": "off" } }))
        .await
        .assert_ok()
        .assert_json_path("areas.0.state", "on")
        .assert_json_path("areas.1.state", "off");

    let stored: serde_json::Value = serde_json::from_str(&stored_areas().await?.unwrap_or_default())?;
    assert_eq!(stored, json!({ "admin": "off", "retired": "off" }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_state_no_area_can_have_is_refused(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;

    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({ "enabled": "yes", "areas": { "notes": "half" } }))
        .await
        .assert_unprocessable();

    let settings = McpSettings::current().await?;
    assert!(settings.is_enabled());
    assert_eq!(settings.state(Area::Notes), AreaState::On);

    Ok(())
}

/// The application with its switches in the database, where a hand can change them.
fn stored_in_the_database() -> Application {
    common::configure().with_envs([("FEATURE_STORE", "database")]).create()
}

/// Writes the areas' switches as a hand or another version of the package might have.
async fn store_areas(value: &str) -> laravel::Result<()> {
    laravel::db::table("features")
        .filter(laravel::db::col("name").eq("mcp-access_areas"))
        .update(laravel::db::values! { value: value })
        .await?;

    Ok(())
}

async fn stored_areas() -> laravel::Result<Option<String>> {
    laravel::db::table("features")
        .filter(laravel::db::col("name").eq("mcp-access_areas"))
        .value("value")
        .await
}

#[laravel::test(app = stored_in_the_database)]
#[expect(clippy::print_stderr, reason = "a test that runs nothing on this database says so")]
async fn the_switches_are_saved_together_or_not_at_all(_app: Application) -> laravel::Result<()> {
    // A trigger makes the database refuse, and MySQL commits the test's transaction when one is created.
    let driver = laravel::db::default_connection()?.driver();
    if matches!(driver, Driver::MySql | Driver::MariaDb) {
        eprintln!("skipped on MySQL and MariaDB: creating a trigger commits the test's transaction there");
        return Ok(());
    }
    McpSettings::current().await?.with_enabled(true).save().await?;
    let stored = async || -> laravel::Result<(Option<String>, Option<String>)> {
        let value = async |name: &str| {
            laravel::db::table("features")
                .filter(laravel::db::col("name").eq(name))
                .value::<String>("value")
                .await
        };
        Ok((value("mcp-access").await?, value("mcp-access_areas").await?))
    };
    let before = stored().await?;
    assert_eq!(before, (Some("true".to_owned()), Some("{}".to_owned())));

    // The database refuses the areas' states, as a full disk or a lost connection would.
    if driver == Driver::Postgres {
        laravel::db::query!(
            "CREATE FUNCTION refuse_areas() RETURNS trigger AS $$
            BEGIN
                IF NEW.name = 'mcp-access_areas' THEN RAISE EXCEPTION 'refused'; END IF;
                RETURN NEW;
            END $$ LANGUAGE plpgsql"
        )
        .statement()
        .await?;
        laravel::db::query!(
            "CREATE TRIGGER refuse_areas BEFORE INSERT OR UPDATE ON features FOR EACH ROW EXECUTE FUNCTION refuse_areas()"
        )
        .statement()
        .await?;
    } else {
        laravel::db::query!(
            "CREATE TRIGGER refuse_new_areas BEFORE INSERT ON features WHEN NEW.name = 'mcp-access_areas'
            BEGIN SELECT RAISE(ABORT, 'refused'); END"
        )
        .statement()
        .await?;
        laravel::db::query!(
            "CREATE TRIGGER refuse_changed_areas BEFORE UPDATE ON features WHEN NEW.name = 'mcp-access_areas'
            BEGIN SELECT RAISE(ABORT, 'refused'); END"
        )
        .statement()
        .await?;
    }

    let saved = McpSettings::current()
        .await?
        .with_enabled(false)
        .with_state(Area::Admin, AreaState::Off)
        .save()
        .await;
    assert!(saved.is_err());
    assert_eq!(
        stored().await?,
        before,
        "MCP stays on when the areas can't be stored with it"
    );

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn a_switch_nobody_can_read_closes_its_area(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    let states = async || {
        app.get("/admin/mcp/settings")
            .header("accept", "application/json")
            .acting_as(&ada)
            .await
            .assert_ok()
            .json()["areas"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|area| format!("{}: {}", area["name"], area["state"]))
            .collect::<Vec<_>>()
    };
    assert_eq!(states().await, [r#""notes": "on""#, r#""admin": "on""#]);

    // A state this version doesn't know closes only its area.
    store_areas(r#"{"notes":"aus","admin":"read_only"}"#).await?;
    assert_eq!(states().await, [r#""notes": "off""#, r#""admin": "read_only""#]);
    assert_eq!(
        stored_areas().await?.as_deref(),
        Some(r#"{"notes":"aus","admin":"read_only"}"#)
    );

    // And states that aren't a map close every area.
    store_areas(r#"["notes"]"#).await?;
    assert_eq!(states().await, [r#""notes": "off""#, r#""admin": "off""#]);
    assert_eq!(stored_areas().await?.as_deref(), Some(r#"["notes"]"#));

    // So do states switched off as a flag.
    store_areas("false").await?;
    assert_eq!(states().await, [r#""notes": "off""#, r#""admin": "off""#]);
    assert_eq!(stored_areas().await?.as_deref(), Some("false"));

    // And states that aren't JSON at all or are gone, which the store replaces with a value that keeps them closed.
    store_areas("kaputt").await?;
    assert_eq!(states().await, [r#""notes": "off""#, r#""admin": "off""#]);
    assert_eq!(stored_areas().await?.as_deref(), Some(r#""unreadable""#));
    laravel::db::table("features")
        .filter(laravel::db::col("name").eq("mcp-access_areas"))
        .delete()
        .await?;
    assert_eq!(states().await, [r#""notes": "off""#, r#""admin": "off""#]);
    assert_eq!(stored_areas().await?.as_deref(), Some(r#""unreadable""#));

    // They stay closed until whoever looks after MCP saves them again.
    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .json(json!({ "enabled": true, "areas": { "notes": "on", "admin": "on" } }))
        .await
        .assert_ok();
    assert_eq!(states().await, [r#""notes": "on""#, r#""admin": "on""#]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_menu_names_the_pages_where_they_are_mounted(_app: Application) -> laravel::Result<()> {
    let menu = menu().await?;
    let items: Vec<(&str, String)> = menu.iter().map(|item| (item.label, item.href.clone())).collect();

    assert_eq!(items.len(), 3);
    assert_eq!(items[0].0, "mcp-access.overview.tokens_title");
    assert!(items[0].1.ends_with("/oversight/mcp/tokens"), "{}", items[0].1);
    assert_eq!(items[1].0, "mcp-access.overview.actions_title");
    assert!(items[1].1.ends_with("/oversight/mcp/actions"), "{}", items[1].1);
    assert_eq!(items[2].0, "mcp-access.settings.title");
    assert!(items[2].1.ends_with("/admin/mcp/settings"), "{}", items[2].1);
    assert!(menu.iter().all(|item| item.flag == "mcp-access"));

    Ok(())
}

async fn listed_tools(app: &Application, token: &str) -> Vec<String> {
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/list")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": meta } }))
        .await
        .assert_ok()
        .json()["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

#[laravel::test(app = stored_in_the_database)]
async fn switches_an_earlier_version_stored_close_once_they_cant_be_read(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;
    let token = ada.token(&[Area::Notes, Area::Admin], Access::ReadWrite).await?;
    let settings = || {
        app.get("/admin/mcp/settings")
            .header("accept", "application/json")
            .acting_as(&ada)
    };
    // An earlier version stored the states without noting that it did, and the first request since reads them.
    settings().await.assert_ok();
    laravel::db::table("features")
        .filter(laravel::db::col("name").eq("mcp-access_areas_stored"))
        .delete()
        .await?;
    store_areas(r#"{"notes":"on","admin":"on"}"#).await?;
    assert!(listed_tools(&app, &token).await.contains(&"notes_add".to_owned()));

    // So states that can't be read later close every area, on the page and for tokens.
    store_areas("kaputt").await?;
    let page = settings().await.assert_ok().json();
    assert_eq!(page["areas"][0]["state"], "off");
    assert_eq!(page["areas"][1]["state"], "off");
    assert_eq!(listed_tools(&app, &token).await, Vec::<String>::new());
    assert_eq!(stored_areas().await?.as_deref(), Some(r#""unreadable""#));

    // So do states that are gone.
    laravel::db::table("features")
        .filter(laravel::db::col("name").eq("mcp-access_areas"))
        .delete()
        .await?;
    assert_eq!(listed_tools(&app, &token).await, Vec::<String>::new());
    assert_eq!(settings().await.assert_ok().json()["areas"][0]["state"], "off");
    assert_eq!(stored_areas().await?.as_deref(), Some(r#""unreadable""#));

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn the_first_requests_at_the_same_moment_find_every_area_on(app: Application) -> laravel::Result<()> {
    let ada = admin().await?;

    // A fresh installation: none of them may take another's first read for states that were stored once and are gone.
    let pages = laravel::task::map(0..20, 20, async |_| -> laravel::Result<_> {
        Ok(app
            .get("/admin/mcp/settings")
            .header("accept", "application/json")
            .acting_as(&ada)
            .await
            .assert_ok()
            .json())
    })
    .await?;

    for page in pages {
        assert_eq!(page["areas"][0]["state"], "on", "{page}");
        assert_eq!(page["areas"][1]["state"], "on", "{page}");
    }
    assert_eq!(stored_areas().await?.as_deref(), Some("{}"));

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn reading_every_feature_closes_switches_that_cant_be_read_rather_than_failing(
    app: Application,
) -> laravel::Result<()> {
    let ada = admin().await?;
    app.get("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_ok();
    store_areas("kaputt").await?;

    assert_eq!(laravel::feature::all().await?["mcp-access_areas"], "unreadable");
    let settings = McpSettings::current().await?;
    assert_eq!(settings.state(Area::Notes), AreaState::Off);
    assert_eq!(settings.state(Area::Admin), AreaState::Off);

    Ok(())
}

#[laravel::test(app = stored_in_the_database)]
async fn reading_every_feature_first_on_a_fresh_installation_notes_no_states_as_stored(
    _app: Application,
) -> laravel::Result<()> {
    let all = laravel::feature::all().await?;

    // Noted as stored, states that go missing later would close every area, though nobody ever switched one.
    assert_ne!(all["mcp-access_areas_stored"], true);
    let noted: Option<String> = laravel::db::table("features")
        .filter(laravel::db::col("name").eq("mcp-access_areas_stored"))
        .value("value")
        .await?;
    assert_ne!(noted.as_deref(), Some("true"));
    laravel::db::table("features")
        .filter(laravel::db::col("name").eq("mcp-access_areas"))
        .delete()
        .await?;
    assert_eq!(McpSettings::current().await?.state(Area::Notes), AreaState::On);

    Ok(())
}
