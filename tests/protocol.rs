mod common;

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{ADMIN, Area, ListNotes, NOTES, Note, User};
use laravel::axum::body::{Body, to_bytes};
use laravel::axum::http::Request;
use laravel::axum::http::header::ACCEPT;
use laravel::feature;
use laravel::model::{create, update};
use laravel::rate_limit::{self, Limit};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};
use laravel_rust_mcp_access::{
    ARGUMENT_UNKNOWN, ARGUMENTS_UNREADABLE, Access, AreaState, Called, Effect, ListedToken, McpAccessServiceProvider,
    McpAction, McpRequest, McpSettings, Origin, Outcome, Tool, WRITE, is_connected, offered_to, reaches,
    record_from_browser,
};
use serde_json::Value;
use tower::ServiceExt;

const VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_META: &str = "io.modelcontextprotocol/clientCapabilities";

/// A request as a client of 2026-07-28 sends it: its version and capabilities in `_meta`, the version, method and
/// tool mirrored in headers.
async fn rpc(app: &Application, token: &str, method: &str, params: Value) -> TestResponse {
    rpc_from(app, Ipv4Addr::LOCALHOST, token, method, params).await
}

/// The same, sent from `address`.
async fn rpc_from(app: &Application, address: Ipv4Addr, token: &str, method: &str, mut params: Value) -> TestResponse {
    let mut meta = serde_json::Map::from_iter([
        (VERSION_META.to_owned(), json!("2026-07-28")),
        (CAPABILITIES_META.to_owned(), json!({})),
    ]);
    if let Some(Value::Object(own)) = params.get_mut("_meta").map(Value::take) {
        meta.extend(own);
    }
    params["_meta"] = Value::Object(meta);
    let mut request = app
        .post("/mcp")
        .with_ip(address)
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);
    if let Some(name) = params["name"].as_str() {
        request = request.header("mcp-name", name);
    }

    request
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        .await
}

/// A request as a client of 2025-11-25 sends it after `initialize`: its version in a header alone.
async fn legacy(app: &Application, token: &str, method: &str, params: Value) -> TestResponse {
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        .await
}

async fn call(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
    let response = rpc(
        app,
        token,
        "tools/call",
        json!({ "name": tool, "arguments": arguments }),
    )
    .await;
    response.assert_ok();
    response.json()
}

async fn listed(app: &Application, token: &str) -> Vec<String> {
    rpc(app, token, "tools/list", json!({}))
        .await
        .json()
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

/// A token of the right shape and checksum that no longer works, as a guess that has to be looked up.
async fn guess() -> laravel::Result<String> {
    let mallory = User::named("Mallory").await?;
    let plain = mallory.token(&[Area::Notes], Access::Read).await?;
    ApiToken::query()
        .filter(ApiToken::holder_id.eq(mallory.id))
        .delete()
        .await?;

    Ok(plain)
}

#[laravel::test(app = common::create)]
async fn a_request_without_a_working_token_is_turned_away_alike(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    let plain = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let expired = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let expired_id: i64 = expired.split('_').nth(1).unwrap().parse()?;
    let mut stale = ApiToken::find_or_fail(expired_id).await?;
    update!(stale {
        expires_at: laravel::now().minus(1.days()).timestamp()
    })
    .await?;

    rpc(&app, "", "ping", json!({}))
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Bearer");
    for token in [
        "cm_1_wrong",
        &plain.replace("cm_", "cm_9"),
        &format!("{plain}x"),
        &expired,
    ] {
        rpc(&app, token, "ping", json!({}))
            .await
            .assert_unauthorized()
            .assert_header("www-authenticate", r#"Bearer error="invalid_token""#);
    }
    app.post("/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_unauthorized();

    rpc(&app, &plain, "ping", json!({}))
        .await
        .assert_ok()
        .assert_json(json!({ "id": 1, "result": {} }));
    update!(ada { is_active: false }).await?;
    rpc(&app, &plain, "ping", json!({})).await.assert_unauthorized();

    app.get("/mcp").await.assert_status(405);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn guessing_tokens_is_slowed_down(app: Application) -> laravel::Result<()> {
    let guess = guess().await?;
    app.freeze_time();
    for _ in 0..30 {
        rpc(&app, &guess, "ping", json!({})).await.assert_unauthorized();
    }

    rpc(&app, &guess, "ping", json!({})).await.assert_status(429);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn once_guessing_is_stopped_even_a_working_token_waits(app: Application) -> laravel::Result<()> {
    let guess = guess().await?;
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let id: i64 = token.split('_').nth(1).unwrap().parse()?;
    for _ in 0..30 {
        rpc(&app, &guess, "ping", json!({})).await.assert_unauthorized();
    }

    // It is told how long to wait in the client's terms, too, before anyone is known to speak another language.
    rpc(&app, &token, "ping", json!({}))
        .await
        .assert_status(429)
        .assert_header("retry-after", "2")
        .assert_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": {
                "code": -32000,
                "message": "Too many attempts. Try again in 2 seconds.",
                "data": { "retryAfter": 2 }
            }
        }));
    assert_eq!(ApiToken::find_or_fail(id).await?.last_used_at, None);
    // The limit is the framework's own, kept where `laravel::rate_limit` keeps it.
    let limit = Limit::per_minute(30);
    rate_limit::check("api-tokens:127.0.0.1", limit).await?.unwrap_err();

    // And it gives an attempt back every two seconds.
    app.travel(1.seconds());
    rpc(&app, &token, "ping", json!({})).await.assert_status(429);
    app.travel(1.seconds());
    rpc(&app, &token, "ping", json!({})).await.assert_ok();
    rpc(&app, &guess, "ping", json!({})).await.assert_unauthorized();
    rpc(&app, &guess, "ping", json!({})).await.assert_status(429);

    // The attempts count in the store `laravel::cache` uses, not a second one of its own.
    laravel::cache::flush().await?;
    rpc(&app, &guess, "ping", json!({})).await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn working_tokens_dont_count_as_failed_attempts(app: Application) -> laravel::Result<()> {
    let guess = guess().await?;
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let (ada_token, bob_token) = (
        ada.token(&[Area::Notes], Access::ReadWrite).await?,
        bob.token(&[Area::Notes], Access::ReadWrite).await?,
    );
    for _ in 0..40 {
        rpc(&app, &ada_token, "ping", json!({})).await.assert_ok();
    }

    for _ in 0..30 {
        rpc(&app, &guess, "ping", json!({})).await.assert_unauthorized();
    }
    rpc(&app, &bob_token, "ping", json!({})).await.assert_status(429);
    // And every address counts its own.
    rpc_from(&app, Ipv4Addr::new(192, 0, 2, 7), &bob_token, "ping", json!({}))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_whose_holder_is_gone_is_turned_away_like_a_guess(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let added = call(&app, &token, "notes_add", json!({ "body": "Milk" })).await;
    assert_eq!(added.pointer("/result/isError"), Some(&json!(false)));

    // Deleted without revoking its tokens, as a careless application might.
    let id = ada.id;
    laravel::db::query!("DELETE FROM users WHERE id = {id}")
        .update()
        .await?;

    for _ in 0..30 {
        rpc(&app, &token, "ping", json!({}))
            .await
            .assert_unauthorized()
            .assert_header("www-authenticate", r#"Bearer error="invalid_token""#);
    }
    rpc(&app, &token, "ping", json!({})).await.assert_status(429);

    // The log still says who it was.
    let logged = McpAction::query().first_or_fail().await?;
    assert_eq!((logged.holder_id, logged.holder_name.as_str()), (id, "Ada"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn switched_off_the_endpoint_is_missing_before_anyone_signs_in(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    McpSettings::current().await?.with_enabled(false).save().await?;

    rpc(&app, &token, "ping", json!({})).await.assert_not_found();
    rpc(&app, "", "ping", json!({})).await.assert_not_found();
    // Nor does it count guesses, which would tell that something is there.
    for _ in 0..31 {
        rpc(&app, "cm_1_guess", "ping", json!({})).await.assert_not_found();
    }

    // The token rested, and works again once MCP is back on.
    McpSettings::current().await?.with_enabled(true).save().await?;
    rpc(&app, &token, "ping", json!({})).await.assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn switched_off_mcp_is_gone_records_nothing_and_comes_back_as_it_was(app: Application) -> laravel::Result<()> {
    let mut boss = User::named("Boss").await?;
    update!(boss { is_admin: true }).await?;
    let token = boss.token(&[Area::Notes, Area::Admin], Access::ReadWrite).await?;
    let spare = boss.token(&[Area::Notes], Access::ReadWrite).await?;
    McpSettings::current()
        .await?
        .with_state(Area::Admin, AreaState::Off)
        .save()
        .await?;
    rpc(&app, &token, "tools/call", json!({ "name": "notes_list" }))
        .await
        .assert_ok();
    let logged = McpAction::query().count().await?;
    let spare_id = ApiToken::query()
        .order_by(ApiToken::id.desc())
        .first()
        .await?
        .or_abort(404)?
        .id;

    feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
    rpc(&app, &token, "tools/list", json!({})).await.assert_not_found();
    rpc(&app, &token, "tools/call", json!({ "name": "notes_list" }))
        .await
        .assert_not_found();
    for page in ["/oversight/mcp/tokens", "/oversight/mcp/actions"] {
        app.get(page)
            .header("accept", "application/json")
            .acting_as(&boss)
            .await
            .assert_not_found();
    }
    app.delete(format!("/oversight/mcp/tokens/{spare_id}"))
        .header("accept", "application/json")
        .acting_as(&boss)
        .await
        .assert_not_found();
    let menu = laravel_rust_mcp_access::menu().await?;
    let labels: Vec<&str> = menu.iter().map(|item| item.label).collect();
    assert_eq!(labels, ["mcp-access.settings.title"]);
    laravel_rust_mcp_access::record_from_browser(&boss, &boss, "service_account_created", json!({})).await?;
    assert_eq!(McpAction::query().count().await?, logged);

    // The settings are the switch: they stay, so that whoever switched MCP off can switch it on again.
    app.put("/admin/mcp/settings")
        .header("accept", "application/json")
        .acting_as(&boss)
        .json(json!({ "enabled": true, "areas": { "admin": "off" } }))
        .await
        .assert_ok()
        .assert_json_path("enabled", true);
    assert_eq!(listed(&app, &token).await, ["notes_list", "notes_add"]);
    rpc(&app, &spare, "ping", json!({})).await.assert_ok();
    assert_eq!(McpAction::query().count().await?, logged);
    app.get("/oversight/mcp/tokens")
        .header("accept", "application/json")
        .acting_as(&boss)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_switched_off_by_its_package_is_not_there(app: Application) -> laravel::Result<()> {
    let mut boss = User::named("Boss").await?;
    update!(boss { is_admin: true }).await?;
    let token = boss.token(&[Area::Notes, Area::Admin], Access::ReadWrite).await?;

    feature::deactivate(common::request_shown).await?;
    assert_eq!(
        listed(&app, &token).await,
        ["notes_list", "notes_add", "admin_users_count"]
    );
    rpc(&app, &token, "tools/call", json!({ "name": "admin_request_shown" }))
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: admin_request_shown" } }));

    feature::activate(common::request_shown).await?;
    rpc(&app, &token, "tools/call", json!({ "name": "admin_request_shown" }))
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "structuredContent": { "from": "the token Laptop" } } }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_area_switched_off_or_to_reading_keeps_its_tools_from_every_token(app: Application) -> laravel::Result<()> {
    let mut boss = User::named("Boss").await?;
    update!(boss { is_admin: true }).await?;
    let everything = boss.token(&[Area::Notes, Area::Admin], Access::ReadWrite).await?;
    let reading = boss.token(&[Area::Notes, Area::Admin], Access::Read).await?;
    let switched = async |notes, admin| -> laravel::Result<()> {
        McpSettings::current()
            .await?
            .with_state(Area::Notes, notes)
            .with_state(Area::Admin, admin)
            .save()
            .await
    };

    switched(AreaState::On, AreaState::Off).await?;
    assert_eq!(listed(&app, &everything).await, ["notes_list", "notes_add"]);
    rpc(&app, &everything, "tools/call", json!({ "name": "admin_users_count" }))
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: admin_users_count" } }));

    switched(AreaState::ReadOnly, AreaState::On).await?;
    assert_eq!(
        listed(&app, &everything).await,
        ["notes_list", "admin_users_count", "admin_request_shown"]
    );
    rpc(
        &app,
        &everything,
        "tools/call",
        json!({ "name": "notes_add", "arguments": { "body": "Milk" } }),
    )
    .await
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: notes_add" } }));
    assert_eq!(Note::query().count().await?, 0);
    // A token that may only read stays at reading where the area is on.
    assert_eq!(
        listed(&app, &reading).await,
        ["notes_list", "admin_users_count", "admin_request_shown"]
    );

    switched(AreaState::On, AreaState::On).await?;
    assert_eq!(
        listed(&app, &everything).await,
        ["notes_list", "notes_add", "admin_users_count", "admin_request_shown"]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn older_clients_begin_with_initialize_and_newer_ones_discover(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    // `initialize` comes before the version is agreed, so without the header.
    for (asked, answered) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("1999-01-01", "2025-11-25"),
    ] {
        let result = app
            .post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": asked, "capabilities": {} },
            }))
            .await
            .assert_ok()
            .json()["result"]
            .clone();
        assert_eq!(result["protocolVersion"], answered);
        assert_eq!(result["serverInfo"]["name"], laravel::config().app.name.as_str());
        assert!(result["capabilities"]["tools"].is_object());
        assert!(result.get("resultType").is_none());
    }

    rpc(&app, &token, "server/discover", json!({}))
        .await
        .assert_ok()
        .assert_json(json!({
            "result": { "supportedVersions": ["2026-07-28", "2025-11-25", "2025-06-18"], "capabilities": { "tools": {} } },
        }));

    let response = rpc(
        &app,
        &token,
        "tools/list",
        json!({ "_meta": { VERSION_META: "2030-01-01" } }),
    )
    .await;
    response.assert_status(400).assert_json(json!({
        "error": { "code": -32022, "data": { "supported": ["2026-07-28", "2025-11-25", "2025-06-18"], "requested": "2030-01-01" } },
    }));

    rpc(&app, &token, "resources/list", json!({}))
        .await
        .assert_status(404)
        .assert_json(json!({ "error": { "code": -32601 } }));
    legacy(&app, &token, "resources/list", json!({}))
        .await
        .assert_ok()
        .assert_json(json!({ "error": { "code": -32601 } }));

    Ok(())
}

/// A request of 2026-07-28 with its `_meta` but without headers: each test adds the ones it means.
fn modern(app: &Application, token: &str, method: &str, mut params: Value) -> laravel::testing::TestRequest {
    params["_meta"] = json!({ VERSION_META: "2026-07-28", CAPABILITIES_META: {} });
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
}

#[laravel::test(app = common::create)]
async fn the_newest_version_needs_its_headers_to_say_what_the_body_says(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let notes = json!({ "name": "notes_list" });
    let mismatch = json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32020 } });

    for request in [
        // The version: missing, or another than the body's.
        modern(&app, &token, "ping", json!({})).header("mcp-method", "ping"),
        modern(&app, &token, "ping", json!({}))
            .header("mcp-protocol-version", "2025-06-18")
            .header("mcp-method", "ping"),
        // The method: missing or another (twice: `server`'s unit tests, a test request holds a header once).
        modern(&app, &token, "ping", json!({})).header("mcp-protocol-version", "2026-07-28"),
        modern(&app, &token, "tools/call", notes.clone())
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/list")
            .header("mcp-name", "notes_list"),
        // The tool: missing, another, or encoded as another.
        modern(&app, &token, "tools/call", notes.clone())
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/call"),
        modern(&app, &token, "tools/call", notes.clone())
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/call")
            .header("mcp-name", "admin_users_count"),
        modern(&app, &token, "tools/call", notes.clone())
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/call")
            .header("mcp-name", "=?base64?bm90ZXNfYWRk?="),
    ] {
        request.await.assert_status(400).assert_json(mismatch.clone());
    }

    // A name sent encoded counts as the name.
    modern(&app, &token, "tools/call", notes)
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/call")
        .header("mcp-name", "=?base64?bm90ZXNfbGlzdA==?=")
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "isError": false } }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_newest_version_needs_the_clients_capabilities_in_every_request(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let sent = |meta: Value| {
        app.post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/list")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": meta } }))
    };

    for meta in [
        json!({ VERSION_META: "2026-07-28" }),
        json!({ VERSION_META: "2026-07-28", CAPABILITIES_META: null }),
        // The header names the newest version, which the body must name too.
        json!({ CAPABILITIES_META: {} }),
    ] {
        sent(meta)
            .await
            .assert_status(400)
            .assert_json(json!({ "error": { "code": -32602 } }));
    }
    sent(json!({ VERSION_META: "2026-07-28", CAPABILITIES_META: {} }))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn older_versions_name_their_version_in_a_header_after_initialize_or_speak_the_oldest(
    app: Application,
) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let ping = |version: Option<&str>| {
        let mut request = app.post("/mcp").header("authorization", format!("Bearer {token}"));
        if let Some(version) = version {
            request = request.header("mcp-protocol-version", version);
        }
        request.json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
    };

    // The specification has a server assume 2025-03-26 without the header; this one takes the oldest it speaks.
    ping(None).await.assert_ok().assert_json(json!({ "result": {} }));
    ping(Some("1999-01-01")).await.assert_status(400).assert_json(json!({
        "error": { "code": -32022, "data": { "requested": "1999-01-01" } },
    }));
    for version in ["2025-06-18", "2025-11-25"] {
        ping(Some(version))
            .await
            .assert_ok()
            .assert_json(json!({ "result": {} }));
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_newest_version_may_keep_the_tool_list_only_for_its_token(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    let tools = rpc(&app, &token, "tools/list", json!({})).await.json();
    assert_eq!(tools["result"]["ttlMs"], 0);
    assert_eq!(tools["result"]["cacheScope"], "private");

    let older = legacy(&app, &token, "tools/list", json!({})).await.json();
    assert!(older["result"]["tools"].is_array());
    assert!(older["result"].get("ttlMs").is_none() && older["result"].get("cacheScope").is_none());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn every_answer_of_the_newest_version_names_the_application(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let server = json!({ "name": laravel::config().app.name, "version": env!("CARGO_PKG_VERSION") });

    for (method, params) in [
        ("ping", json!({})),
        ("server/discover", json!({})),
        ("tools/list", json!({})),
        ("tools/call", json!({ "name": "notes_list" })),
    ] {
        let answer = rpc(&app, &token, method, params).await.json();
        assert_eq!(
            answer["result"]["_meta"]["io.modelcontextprotocol/serverInfo"], server,
            "{method}"
        );
    }
    let older = legacy(&app, &token, "ping", json!({})).await.json();
    assert!(older["result"].get("_meta").is_none());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn what_isnt_a_single_request_gets_the_protocols_answer(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let authorized =
        |request: laravel::testing::TestRequest| request.header("authorization", format!("Bearer {token}"));

    authorized(app.post("/mcp"))
        .json(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await
        .assert_status(202);
    authorized(app.post("/mcp"))
        .json(json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }]))
        .await
        .assert_status(400)
        .assert_json(json!({ "error": { "code": -32600 } }));
    for id in [json!(null), json!(1.5), json!({ "a": 1 })] {
        authorized(app.post("/mcp"))
            .json(json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }))
            .await
            .assert_status(400)
            .assert_json(json!({ "id": null, "error": { "code": -32600 } }));
    }
    for content_type in ["application/json", "text/plain"] {
        authorized(app.post("/mcp"))
            .header("content-type", content_type)
            .body("{not json")
            .await
            .assert_status(400)
            .assert_json(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700 } }));
    }
    // An origin other than the application's (sent twice or in other than visible ASCII: `server`'s unit tests, a
    // test request sends neither).
    authorized(app.post("/mcp"))
        .header("origin", "https://elsewhere.example")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_forbidden();
    authorized(app.post("/mcp"))
        .header("content-type", "application/json")
        .body(format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"pad":"{}"}}}}"#,
            "x".repeat(300 * 1024)
        ))
        .await
        .assert_status(413);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_sees_only_the_tools_of_its_areas_that_its_user_may_use(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let mut boss = create!(User {
        name: "Boss",
        password: "secret",
        is_admin: true
    })
    .await?;

    assert_eq!(
        listed(&app, &ada.token(&[Area::Notes], Access::ReadWrite).await?).await,
        ["notes_list", "notes_add"]
    );
    assert_eq!(
        listed(&app, &ada.token(&[Area::Notes], Access::Read).await?).await,
        ["notes_list"]
    );
    let everything = boss.token(&[Area::Notes, Area::Admin], Access::ReadWrite).await?;
    assert_eq!(
        listed(&app, &everything).await,
        ["notes_list", "notes_add", "admin_users_count", "admin_request_shown"]
    );
    assert_eq!(
        listed(&app, &boss.token(&[Area::Notes], Access::ReadWrite).await?).await,
        ["notes_list", "notes_add"]
    );

    let tools = rpc(&app, &everything, "tools/list", json!({})).await.json();
    assert_eq!(
        tools.pointer("/result/tools/0/description"),
        Some(&json!("Your notes, Boss."))
    );
    assert_eq!(
        tools.pointer("/result/tools/0/annotations"),
        Some(
            &json!({ "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false })
        )
    );
    assert_eq!(
        tools.pointer("/result/tools/1/annotations"),
        Some(
            &json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false })
        ),
        "adding a note adds another each time and overwrites nothing"
    );
    assert_eq!(
        tools.pointer("/result/tools/1/inputSchema/required"),
        Some(&json!(["body"]))
    );
    assert_eq!(
        tools.pointer("/result/tools/1/inputSchema/additionalProperties"),
        Some(&json!(false)),
        "a client learns that the tool refuses fields its schema doesn't name"
    );

    // The boss loses the admin rights the token was made with.
    update!(boss { is_admin: false }).await?;
    assert_eq!(listed(&app, &everything).await, ["notes_list", "notes_add"]);
    for (token, tool) in [
        (&everything, "admin_users_count"),
        (&ada.token(&[Area::Notes], Access::Read).await?, "notes_add"),
    ] {
        rpc(&app, token, "tools/call", json!({ "name": tool }))
            .await
            .assert_ok()
            .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }
    rpc(&app, &everything, "tools/call", json!({ "name": "nothing" }))
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: nothing" } }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_reaches_no_area_its_holder_may_not_reach_whatever_it_was_given(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    // Granting every area, the API tokens give her a token for the administration.
    let given = ada.create_token("Laptop").abilities([ADMIN, WRITE]).await?;
    let token = ApiToken::find_or_fail(given.token.id).await?;
    let plain = given.plain_text_token.expose();

    assert!(token.can(ADMIN));
    assert!(!reaches(&ada, &token, Area::Admin).await?);
    assert_eq!(listed(&app, plain).await, Vec::<String>::new());
    for tool in ["admin_users_count", "admin_request_shown"] {
        rpc(&app, plain, "tools/call", json!({ "name": tool }))
            .await
            .assert_ok()
            .assert_json(json!({ "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } }));
    }

    let mut ada = ada;
    update!(ada { is_admin: true }).await?;
    assert!(reaches(&ada, &token, Area::Admin).await?);
    assert_eq!(listed(&app, plain).await, ["admin_users_count", "admin_request_shown"]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_application_may_hold_a_token_to_less_than_its_holder_reaches(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let everyday = ada.create_token("Everyday").abilities([NOTES, ADMIN]).await?;
    let ticked = ada.create_token("Laptop").abilities([NOTES, ADMIN]).await?;

    assert!(!reaches(&ada, &ApiToken::find_or_fail(everyday.token.id).await?, Area::Admin).await?);
    let listed_everyday = listed(&app, everyday.plain_text_token.expose()).await;
    assert!(listed_everyday.contains(&"notes_list".to_owned()));
    assert!(!listed_everyday.contains(&"admin_users_count".to_owned()));
    rpc(
        &app,
        everyday.plain_text_token.expose(),
        "tools/call",
        json!({ "name": "admin_users_count" }),
    )
    .await
    .assert_ok()
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: admin_users_count" } }));

    assert!(reaches(&ada, &ApiToken::find_or_fail(ticked.token.id).await?, Area::Admin).await?);
    assert!(
        listed(&app, ticked.plain_text_token.expose())
            .await
            .contains(&"admin_users_count".to_owned())
    );
    assert_eq!(
        offered_to(&ada).await?.len(),
        2,
        "giving the area asks about the holder alone"
    );

    Ok(())
}

/// The log's check can't name `token_id` on MySQL and MariaDB, so there the package's own ways of logging keep it
/// right: a token's id only with a call through the token, gone with the token.
#[laravel::test(app = common::create)]
async fn the_log_keeps_a_tokens_id_only_for_a_call_through_it(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    call(&app, &token, "notes_add", json!({ "body": "Milk" })).await;
    call(&app, &token, "notes_add", json!({ "body": "" })).await;
    record_from_browser(&ada, &ada, "notes_cleared", json!({})).await?;
    let with_token_id = async || {
        laravel::db::table("mcp_actions")
            .filter(laravel::db::col("token_id").is_not_null())
            .count()
            .await
    };
    let token_id_without_its_call = async || {
        laravel::db::query!(
            "SELECT COUNT(*) FROM mcp_actions
            WHERE token_id IS NOT NULL
                AND (token_name IS NULL OR by_type IS NOT NULL OR by_id IS NOT NULL OR by_name IS NOT NULL)"
        )
        .scalar::<i64>()
        .await
    };

    assert_eq!(with_token_id().await?, 2);
    assert_eq!(token_id_without_its_call().await?, Some(0));

    ada.revoke_tokens().await?;
    assert_eq!(with_token_id().await?, 0);
    assert_eq!(McpAction::query().count().await?, 3);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_does_its_work_and_every_write_is_logged(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;

    let added = call(
        &app,
        &token,
        "notes_add",
        json!({ "body": "Milk", "New_Password": "hunter2" }),
    )
    .await;
    assert_eq!(added.pointer("/result/isError"), Some(&json!(false)));
    let listed = call(&app, &token, "notes_list", json!({})).await;
    assert_eq!(
        listed.pointer("/result/structuredContent"),
        Some(&json!({ "notes": ["Milk"] }))
    );
    assert_eq!(
        listed.pointer("/result/content/0/text"),
        Some(&json!(r#"{"notes":["Milk"]}"#))
    );

    let invalid = call(&app, &token, "notes_add", json!({ "body": "" })).await;
    assert_eq!(invalid.pointer("/result/isError"), Some(&json!(true)));
    assert_eq!(
        invalid.pointer("/result/structuredContent/errors/body/0"),
        Some(&json!("The body field is required."))
    );
    for (body, text) in [
        ("hidden", "[mcp-access.not_found] Not found."),
        ("forbidden", "[mcp-access.forbidden] You may not do that."),
        ("boom", "[mcp-access.failed] Something went wrong."),
    ] {
        let refused = call(&app, &token, "notes_add", json!({ "body": body })).await;
        assert_eq!(refused.pointer("/result/isError"), Some(&json!(true)));
        assert_eq!(refused.pointer("/result/content/0/text"), Some(&json!(text)));
    }

    // What failed left nothing behind but its entry in the log.
    let notes = Note::query().get().await?;
    assert_eq!(
        notes.iter().map(|note| note.body.as_str()).collect::<Vec<_>>(),
        ["Milk"]
    );
    let log = McpAction::query().order_by(McpAction::id.asc()).get().await?;
    assert_eq!(
        log.iter().map(|action| action.outcome).collect::<Vec<_>>(),
        [
            Outcome::Done,
            Outcome::Invalid,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Failed
        ]
    );
    assert!(
        log.iter()
            .all(|action| action.holder_id == ada.id && action.holder_name == "Ada" && action.tool == "notes_add")
    );
    assert!(matches!(&log[0].origin(), Origin::Token { id: Some(_), name } if name == "Laptop"));
    assert_eq!(
        log[0].arguments.0,
        json!({ "body": "Milk", "New_Password": "[removed]" }),
        "secrets are logged as removed whatever their case"
    );

    // A revoked token's entries stay, still naming it.
    ApiToken::query().delete().await?;
    let kept = McpAction::find_or_fail(log[0].id).await?.origin();
    assert_eq!(
        kept,
        Origin::Token {
            id: None,
            name: "Laptop".to_owned()
        }
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_keeps_its_own_secret_and_write_only_arguments_out_of_the_log(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    call(
        &app,
        &token,
        "notes_add",
        json!({ "body": "Milk", "color": "blue", "reminder": "Call Bob at 0171 2345678" }),
    )
    .await;

    let logged = McpAction::query().first_or_fail().await?;
    assert_eq!(
        logged.arguments.0,
        json!({ "body": "Milk", "color": "[removed]", "reminder": "[removed]" })
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_refusal_tells_its_reason_and_nothing_a_developer_added(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    for (body, text) in [
        ("only the author", "Only the author may change this."),
        ("denied", "Notes are read-only on Sundays."),
        ("with context", "Only the author may change this."),
        ("wrapped", "You may not export this."),
        ("of its own status", "Exports are closed for this account."),
        ("refused in context", "Exports are closed for this account."),
        ("closed today", "Notes are closed today."),
        ("behind anyhow", FORBIDDEN),
        ("denied, no reason", FORBIDDEN),
        ("forbidden", FORBIDDEN),
        ("boom", "[mcp-access.failed] Something went wrong."),
    ] {
        let refused = call(&app, &token, "notes_add", json!({ "body": body })).await;
        assert_eq!(refused.pointer("/result/isError"), Some(&json!(true)), "{body}");
        assert_eq!(refused.pointer("/result/content/0/text"), Some(&json!(text)), "{body}");
        assert!(!refused.to_string().contains("10.0.0.5"), "{body}: {refused}");
        assert!(!refused.to_string().contains("/srv/app"), "{body}: {refused}");
    }
    let outcomes = McpAction::query().order_by(McpAction::id.asc()).get().await?;
    assert_eq!(
        outcomes.iter().map(|action| action.outcome).collect::<Vec<_>>(),
        [
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Denied,
            Outcome::Failed
        ]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_that_cant_do_what_is_asked_says_why_and_nothing_of_the_database(
    app: Application,
) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let failed = "[mcp-access.failed] Something went wrong.";

    for (body, text, outcome) in [
        ("paid already", "The invoice is paid already.", Outcome::Denied),
        ("conflict", "[mcp-access.refused] That can't be done.", Outcome::Denied),
        ("gone for good", "That note was deleted.", Outcome::Denied),
        ("hidden", "[mcp-access.not_found] Not found.", Outcome::Denied),
        ("missing model", "[mcp-access.not_found] Not found.", Outcome::Denied),
        ("taken", "[mcp-access.refused] That can't be done.", Outcome::Denied),
        ("signed out", failed, Outcome::Failed),
        ("boom", failed, Outcome::Failed),
    ] {
        let params = json!({ "name": "notes_add", "arguments": { "body": body } });
        let answer = rpc(&app, &token, "tools/call", params).await;
        if outcome == Outcome::Denied {
            answer.assert_nothing_reported();
        } else if body == "boom" {
            answer.assert_reported::<std::io::Error>();
        }
        let refused = answer.json();
        assert_eq!(refused.pointer("/result/isError"), Some(&json!(true)), "{body}");
        assert_eq!(refused.pointer("/result/content/0/text"), Some(&json!(text)), "{body}");
        for secret in ["/srv/app", "notes", "INSERT", "Note`"] {
            assert!(!refused.to_string().contains(secret), "{body}: {refused}");
        }
        let logged = McpAction::query()
            .order_by(McpAction::id.desc())
            .first_or_fail()
            .await?;
        assert_eq!(logged.outcome, outcome, "{body}");
    }

    Ok(())
}

/// The holder's own words for a refusal that tells no reason of its own.
const FORBIDDEN: &str = "[mcp-access.forbidden] You may not do that.";

/// Refused with the reasons of `bodies`, checked to name nothing a developer added nor any cause: each answered with
/// the holder's own words, as a refusal.
async fn refused_in_the_holders_words(app: &Application, bodies: &[&str]) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    for body in bodies {
        let refused = call(app, &token, "notes_add", json!({ "body": body })).await;
        assert_eq!(refused.pointer("/result/isError"), Some(&json!(true)), "{body}");
        assert_eq!(
            refused.pointer("/result/content/0/text"),
            Some(&json!(FORBIDDEN)),
            "{body}: {refused}"
        );
        for secret in ["10.0.0.5", "/srv/app", "SELECT", "MCP tool"] {
            assert!(!refused.to_string().contains(secret), "{body}: {refused}");
        }
    }
    let outcomes = McpAction::query().order_by(McpAction::id.asc()).get().await?;
    assert_eq!(
        outcomes.iter().map(|action| action.outcome).collect::<Vec<_>>(),
        vec![Outcome::Denied; bodies.len()]
    );

    Ok(())
}

fn refusals_answered_as_server_errors_in_debug_mode() -> Application {
    common::configure()
        .with_envs([("APP_DEBUG", "true")])
        .with_errors(|errors, _| {
            errors.status::<common::ExportRefused>(500);
            errors.status::<std::io::Error>(503);
        })
        .create()
}

#[laravel::test(app = refusals_answered_as_server_errors_in_debug_mode)]
async fn a_refusal_the_application_answers_as_a_server_error_tells_no_more_in_debug_mode(
    app: Application,
) -> laravel::Result<()> {
    refused_in_the_holders_words(
        &app,
        &[
            "behind anyhow",
            "refused in context",
            "of its own status",
            "closed today",
        ],
    )
    .await
}

fn causes_answered_as_conflicts() -> Application {
    common::configure()
        .with_envs([("APP_DEBUG", "false")])
        .with_errors(|errors, _| {
            errors.status::<std::io::Error>(409);
        })
        .create()
}

#[laravel::test(app = causes_answered_as_conflicts)]
async fn a_refusal_whose_cause_the_application_gives_a_status_of_its_own_names_no_cause(
    app: Application,
) -> laravel::Result<()> {
    refused_in_the_holders_words(&app, &["closed today", "behind anyhow"]).await
}

#[laravel::test(app = common::create)]
async fn arguments_that_dont_fit_are_named_field_by_field(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    // A field left out or of the wrong type is named by its rule, not refused as arguments that don't fit the schema.
    for (params, field, message) in [
        (json!({ "name": "notes_add" }), "body", "The body field is required."),
        (
            json!({ "name": "notes_add", "arguments": {} }),
            "body",
            "The body field is required.",
        ),
        (
            json!({ "name": "notes_add", "arguments": { "body": 5 } }),
            "body",
            "The body field must be a string.",
        ),
        (
            json!({ "name": "notes_add", "arguments": { "body": "Milk", "color": "pink" } }),
            "color",
            ARGUMENTS_UNREADABLE,
        ),
    ] {
        let answer = rpc(&app, &token, "tools/call", params.clone()).await.json();

        assert_eq!(answer.pointer("/result/isError"), Some(&json!(true)), "{params}");
        assert_eq!(
            answer.pointer(&format!("/result/structuredContent/errors/{field}/0")),
            Some(&json!(message)),
            "{params}: {answer}"
        );
    }
    assert_eq!(Note::query().count().await?, 0);

    // And a call whose parameters aren't a call at all is told so by the protocol.
    for params in [
        json!({ "name": 5 }),
        json!({ "name": "notes_add", "arguments": ["Milk"] }),
        json!({ "name": "notes_add", "arguments": null }),
        json!({ "name": "notes_add", "arguments": { "body": "Milk" }, "inputResponses": null }),
    ] {
        legacy(&app, &token, "tools/call", params)
            .await
            .assert_ok()
            .assert_json_path("error.code", -32602);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_field_the_tool_doesnt_know_is_refused_by_name_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    let answer = rpc(
        &app,
        &token,
        "tools/call",
        json!({ "name": "notes_add", "arguments": { "body": "Milk", "tint": "blue", "pinned": true } }),
    )
    .await
    .json();

    assert_eq!(answer.pointer("/result/isError"), Some(&json!(true)), "{answer}");
    assert_eq!(
        answer.pointer("/result/structuredContent/errors"),
        Some(&json!({ "tint": [ARGUMENT_UNKNOWN], "pinned": [ARGUMENT_UNKNOWN] })),
        "{answer}"
    );
    assert_eq!(Note::query().count().await?, 0);
    let logged = McpAction::query().first_or_fail().await?;
    assert_eq!(logged.outcome, Outcome::Invalid);
    assert_eq!(
        logged.arguments.0,
        json!({ "body": "Milk" }),
        "only what the tool declares is logged"
    );

    // A tool that reads none refuses one too; and what the tool says first, such as that a record isn't there, it still
    // says first.
    for (tool, arguments, text) in [
        (
            "notes_list",
            json!({ "mine": true }),
            "mine: The tool has no such field.",
        ),
        (
            "notes_add",
            json!({ "body": "hidden", "tint": "blue" }),
            "[mcp-access.not_found] Not found.",
        ),
    ] {
        let answer = rpc(
            &app,
            &token,
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )
        .await
        .json();
        assert_eq!(answer.pointer("/result/content/0/text"), Some(&json!(text)), "{answer}");
    }

    // Without the fields it doesn't know, the same note is added.
    let added = rpc(
        &app,
        &token,
        "tools/call",
        json!({ "name": "notes_add", "arguments": { "body": "Milk" } }),
    )
    .await
    .json();
    assert_eq!(added.pointer("/result/isError"), Some(&json!(false)), "{added}");
    assert_eq!(Note::query().count().await?, 1);

    Ok(())
}

/// Shows a note before it is added, and whether it would be pinned: read in two steps, as a tool that finds its record
/// before it reads what to change. Its schema names `draft`, which it never reads, but not `pin`, as one leaves out a
/// field that only the browser sends. It counts its previews where no transaction undoes them, in [`PREVIEWS`], once
/// it knows each field.
struct PreviewNote;

/// How many notes [`PreviewNote`] showed.
static PREVIEWS: AtomicUsize = AtomicUsize::new(0);

/// What [`PreviewNote`] reads first.
#[laravel::input]
struct Pinned {
    pin: Option<bool>,
}

/// What [`PreviewNote`] reads after.
#[laravel::input]
struct Previewed {
    #[validate(required)]
    body: String,
}

impl Tool<User> for PreviewNote {
    fn name(&self) -> &'static str {
        "notes_preview"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Previews a note.".to_owned()
    }

    fn input_schema(&self) -> serde_json::Map<String, Value> {
        let schema = json!({
            "type": "object",
            "properties": { "body": { "type": "string" }, "draft": { "type": "boolean" } },
        });
        schema.as_object().cloned().unwrap_or_default()
    }

    fn call<'a>(&'a self, _: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let pinned: Pinned = laravel_rust_mcp_access::arguments(arguments.clone()).await?;
            let previewed: Previewed = laravel_rust_mcp_access::arguments(arguments).await?;
            laravel_rust_mcp_access::refuse_unknown_arguments()?;
            PREVIEWS.fetch_add(1, Ordering::SeqCst);

            Ok(json!({ "body": previewed.body, "pin": pinned.pin }))
        })
    }
}

/// The test application with a tool that reads its arguments in two steps.
fn previewing() -> Application {
    common::configure_with_tools(
        |provider| provider,
        common::api_tokens(),
        || vec![Arc::new(PreviewNote)],
    )
    .refresh_database()
    .create()
}

#[laravel::test(app = previewing)]
async fn a_field_one_step_reads_or_the_schema_names_is_no_reason_to_refuse(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    let answer = rpc(
        &app,
        &token,
        "tools/call",
        json!({ "name": "notes_preview", "arguments": { "body": "Milk", "pin": true, "draft": true } }),
    )
    .await
    .json();
    assert_eq!(
        answer.pointer("/result/structuredContent"),
        Some(&json!({ "body": "Milk", "pin": true })),
        "{answer}"
    );

    assert_eq!(PREVIEWS.load(Ordering::SeqCst), 1);

    // Neither step reads this one, nor does the schema name it: refused before the tool counts it.
    let answer = rpc(
        &app,
        &token,
        "tools/call",
        json!({ "name": "notes_preview", "arguments": { "body": "Milk", "pinned": true } }),
    )
    .await
    .json();
    assert_eq!(
        answer.pointer("/result/structuredContent/errors"),
        Some(&json!({ "pinned": [ARGUMENT_UNKNOWN] })),
        "{answer}"
    );
    assert_eq!(PREVIEWS.load(Ordering::SeqCst), 1);

    Ok(())
}

/// Finds the notes of a person or a team: its arguments are an enum, whose variants have fields of their own.
struct FindNotes;

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Wanted {
    User { user: i64 },
    Team { team: i64, archived: Option<bool> },
}

impl Tool<User> for FindNotes {
    fn name(&self) -> &'static str {
        "notes_find"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Finds notes.".to_owned()
    }

    fn input_schema(&self) -> serde_json::Map<String, Value> {
        laravel_rust_mcp_access::schema::<Wanted>()
    }

    fn call<'a>(&'a self, _: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let wanted: Wanted = serde_json::from_value(arguments)?;

            Ok(match wanted {
                Wanted::User { user } => json!({ "user": user }),
                Wanted::Team { team, archived } => json!({ "team": team, "archived": archived }),
            })
        })
    }
}

/// The test application with a tool whose arguments are an enum.
fn finding() -> Application {
    common::configure_with_tools(|provider| provider, common::api_tokens(), || vec![Arc::new(FindNotes)])
        .refresh_database()
        .create()
}

#[laravel::test(app = finding)]
async fn a_field_the_variant_sent_doesnt_have_is_refused_by_name(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let find = async |arguments: Value| {
        rpc(
            &app,
            &token,
            "tools/call",
            json!({ "name": "notes_find", "arguments": arguments }),
        )
        .await
        .json()
    };

    for (arguments, unknown) in [
        (json!({ "kind": "user", "user": 5, "naem": "x" }), "naem"),
        (json!({ "kind": "user", "user": 5, "team": 3 }), "team"),
        (
            json!({ "kind": "team", "team": 3, "archived": true, "user": 5 }),
            "user",
        ),
    ] {
        let answer = find(arguments).await;
        assert_eq!(
            answer.pointer("/result/structuredContent/errors"),
            Some(&json!({ unknown: [ARGUMENT_UNKNOWN] })),
            "{answer}"
        );
    }
    for (arguments, found) in [
        (json!({ "kind": "user", "user": 5 }), json!({ "user": 5 })),
        (
            json!({ "kind": "team", "team": 3, "archived": true }),
            json!({ "team": 3, "archived": true }),
        ),
    ] {
        let answer = find(arguments).await;
        assert_eq!(answer.pointer("/result/structuredContent"), Some(&found), "{answer}");
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn arguments_of_null_are_refused_before_any_tool_is_looked_up(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    // A tool the token may use, one it may not and one that doesn't exist get the same answer, so it tells nothing.
    for tool in ["notes_add", "admin_users_count", "nothing"] {
        rpc(&app, &token, "tools/call", json!({ "name": tool, "arguments": null }))
            .await
            .assert_ok()
            .assert_exact_json(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "error": { "code": -32602, "message": "invalid type: null, expected a map" },
            }));
    }
    assert_eq!(Note::query().count().await?, 0);
    assert_eq!(McpAction::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_that_logs_its_request_shows_no_token(app: Application) -> laravel::Result<()> {
    let mut boss = User::named("Boss").await?;
    update!(boss { is_admin: true }).await?;
    let token = boss.token(&[Area::Admin], Access::ReadWrite).await?;

    let answer = rpc(&app, &token, "tools/call", json!({ "name": "admin_request_shown" }))
        .await
        .json();
    let shown = answer
        .pointer("/result/structuredContent/request")
        .and_then(Value::as_str)
        .unwrap();

    let secret = token.rsplit('_').next().unwrap();
    assert!(!shown.contains(secret), "{shown}");
    assert!(!shown.contains("secret_hash"), "{shown}");
    assert!(shown.contains(r#"path: "/mcp""#), "{shown}");
    assert!(
        shown.contains(&format!("token: {}", token.split('_').nth(1).unwrap())),
        "{shown}"
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_last_use_is_noted_at_most_once_a_minute(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let id: i64 = token.split('_').nth(1).unwrap().parse()?;
    assert_eq!(ApiToken::find_or_fail(id).await?.last_used_at, None);

    rpc(&app, &token, "ping", json!({})).await.assert_ok();
    let first = ApiToken::find_or_fail(id).await?.last_used_at.unwrap();
    rpc(&app, &token, "ping", json!({})).await.assert_ok();
    assert_eq!(ApiToken::find_or_fail(id).await?.last_used_at, Some(first));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_client_is_noted_as_it_introduces_itself(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let id: i64 = token.split('_').nth(1).unwrap().parse()?;
    let client = async || -> laravel::Result<Option<String>> {
        let token = ApiToken::find_or_fail(id).await?;
        let listed = serde_json::to_value(ListedToken::new::<Area>(token, String::new()).await?)?;

        Ok(listed["last_client"].as_str().map(str::to_owned))
    };
    let sent = |agent: &str, params: Value| {
        let version = params.pointer(&format!("/_meta/{}", VERSION_META.replace('/', "~1")));
        app.post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .header("user-agent", agent)
            .header(
                "mcp-protocol-version",
                version.and_then(Value::as_str).unwrap_or("2025-11-25"),
            )
            .header("mcp-method", "ping")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": params }))
    };

    // Without a name of its own, its agent is a guess.
    sent("curl/8.5.0", json!({})).await.assert_ok();
    assert_eq!(client().await?.as_deref(), Some("curl/8.5.0"));

    // The name it gives in `initialize` replaces the guess at once, though the guess was used within the minute.
    legacy(
        &app,
        &token,
        "initialize",
        json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "claude-code", "version": "2.1.0" },
        }),
    )
    .await
    .assert_ok();
    assert_eq!(client().await?.as_deref(), Some("claude-code 2.1.0"));
    sent("node", json!({})).await.assert_ok();
    assert_eq!(client().await?.as_deref(), Some("claude-code 2.1.0"));

    // So does the name in every request's `_meta` since 2026-07-28, noted with the use a minute later, kept without
    // control characters and short.
    app.travel(61.seconds());
    let long = format!("cursor\u{7}{}", "x".repeat(300));
    sent(
        "node",
        json!({ "_meta": {
            VERSION_META: "2026-07-28",
            CAPABILITIES_META: {},
            "io.modelcontextprotocol/clientInfo": { "name": long },
        } }),
    )
    .await
    .assert_ok();
    let noted = client().await?.unwrap();
    assert!(noted.starts_with("cursorxxx"), "{noted}");
    assert_eq!(noted.chars().count(), 255);

    // And without the invisible characters that would turn it around or pass it off as another client.
    app.travel(61.seconds());
    sent(
        "node",
        json!({ "_meta": {
            VERSION_META: "2026-07-28",
            CAPABILITIES_META: {},
            "io.modelcontextprotocol/clientInfo": { "name": "\u{202E}evil\u{200B}-code\u{2066}\u{FEFF}\u{E0041}" },
        } }),
    )
    .await
    .assert_ok();
    assert_eq!(client().await?.as_deref(), Some("evil-code"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_counts_as_connected_while_used_within_ten_minutes(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    let id: i64 = token.split('_').nth(1).unwrap().parse()?;
    let mut stored = ApiToken::find_or_fail(id).await?;
    assert!(!is_connected(&stored));

    rpc(&app, &token, "ping", json!({})).await.assert_ok();
    stored = ApiToken::find_or_fail(id).await?;
    assert!(is_connected(&stored));

    update!(stored {
        last_used_at: Some(laravel::now().minus(11.minutes()).timestamp())
    })
    .await?;
    assert!(!is_connected(&stored));
    update!(stored {
        last_used_at: Some(laravel::now().timestamp()),
        expires_at: laravel::now().minus(1.minutes()).timestamp()
    })
    .await?;
    assert!(!is_connected(&stored) && stored.is_expired());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_body_too_large_is_refused_before_anyone_signs_in(app: Application) -> laravel::Result<()> {
    app.post("/mcp")
        .header("content-type", "application/json")
        .body(format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"pad":"{}"}}}}"#,
            "x".repeat(300 * 1024)
        ))
        .await
        .assert_status(413);
    app.delete("/mcp").await.assert_status(405);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_applications_own_pages_may_call(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("origin", laravel::url::to("/").trim_end_matches('/'))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_ok();
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("origin", "https://elsewhere.example")
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_forbidden()
        .assert_header("content-type", "application/json")
        .assert_exact_json(turned_away("origin", &json!(1)));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_makes_at_most_50_requests_a_minute_and_learns_when_to_go_on(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    app.freeze_time();

    for _ in 0..50 {
        rpc(&app, &token, "ping", json!({})).await.assert_ok();
    }

    rpc(&app, &token, "ping", json!({}))
        .await
        .assert_status(429)
        .assert_header("retry-after", "2")
        .assert_header("x-ratelimit-limit", "50")
        .assert_header("x-ratelimit-remaining", "0")
        .assert_header("content-type", "application/json")
        .assert_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": {
                "code": -32000,
                "message": "[mcp-access.try_again_in] Too many attempts. Try again in 2 seconds.",
                "data": { "retryAfter": 2 }
            }
        }));
    app.travel(1.seconds());
    rpc(&app, &token, "ping", json!({})).await.assert_status(429);
    app.travel(200.milliseconds());
    rpc(&app, &token, "ping", json!({})).await.assert_ok();

    Ok(())
}

fn limited_to_three_a_minute() -> Application {
    common::configure_with(|provider| provider.limit(Limit::per_minute(3))).create()
}

#[laravel::test(app = limited_to_three_a_minute)]
async fn the_application_sets_how_many_requests_a_token_makes(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;

    for _ in 0..3 {
        rpc(&app, &token, "ping", json!({})).await.assert_ok();
    }
    rpc(&app, &token, "ping", json!({}))
        .await
        .assert_status(429)
        .assert_header("x-ratelimit-limit", "3");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_reading_tool_over_1_mib_asks_for_less_and_a_writing_one_answers_in_full(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    create!(Note {
        user_id: ada.id,
        body: "short"
    })
    .await?;

    let listed = call(&app, &token, "notes_list", json!({})).await;
    assert_eq!(
        listed.pointer("/result/structuredContent"),
        Some(&json!({ "notes": ["short"] }))
    );

    create!(Note {
        user_id: ada.id,
        body: "huge"
    })
    .await?;
    let listed = call(&app, &token, "notes_list", json!({})).await;
    assert_eq!(listed.pointer("/result/isError"), Some(&json!(true)));
    assert_eq!(
        listed.pointer("/result/content/0/text"),
        Some(&json!(
            "[mcp-access.too_large] The answer is larger than 1 MiB. Ask for less, such as with a filter or a smaller page."
        ))
    );
    assert_eq!(listed.pointer("/result/structuredContent"), None);
    assert!(listed.to_string().len() < 1024, "{listed}");

    // A writing tool has done its work by then, and answers in full whatever its size.
    let added = call(&app, &token, "notes_add", json!({ "body": "huge" })).await;
    assert_eq!(added.pointer("/result/isError"), Some(&json!(false)));
    let body = added
        .pointer("/result/structuredContent/body")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(body.len() > 1024 * 1024, "{}", body.len());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_reading_tool_answers_up_to_exactly_1_mib(app: Application) -> laravel::Result<()> {
    for (name, body, answered) in [("Ada", "1 MiB", true), ("Bea", "1 MiB and a byte", false)] {
        let user = User::named(name).await?;
        let token = user.token(&[Area::Notes], Access::ReadWrite).await?;
        create!(Note {
            user_id: user.id,
            body: body
        })
        .await?;

        let listed = call(&app, &token, "notes_list", json!({})).await;

        let structured = listed.pointer("/result/structuredContent");
        assert_eq!(structured.is_some(), answered, "{body}");
        if let Some(structured) = structured {
            assert_eq!(serde_json::to_string(structured)?.len(), 1024 * 1024);
        }
        assert_eq!(listed.pointer("/result/isError"), Some(&json!(!answered)), "{body}");
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_that_has_to_wait_tells_for_how_long(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    app.freeze_time();

    let busy = call(&app, &token, "notes_add", json!({ "body": "busy" })).await;
    assert_eq!(busy.pointer("/result/isError"), Some(&json!(true)));
    assert_eq!(
        busy.pointer("/result/content/0/text"),
        Some(&json!(
            "[mcp-access.try_again_in] Too many attempts. Try again in 60 seconds."
        ))
    );
    assert_eq!(
        busy.pointer("/result/structuredContent"),
        Some(&json!({ "retryAfter": 60 }))
    );

    // A tool that doesn't say how long gets no number made up for it.
    let crowded = call(&app, &token, "notes_add", json!({ "body": "crowded" })).await;
    assert_eq!(
        crowded.pointer("/result/content/0/text"),
        Some(&json!(
            "[mcp-access.too_many_attempts] Too many attempts. Try again in a moment."
        ))
    );
    assert_eq!(crowded.pointer("/result/structuredContent"), None);

    let outcomes = McpAction::query().get().await?.into_iter().map(|action| action.outcome);
    assert_eq!(outcomes.collect::<Vec<_>>(), [Outcome::Denied, Outcome::Denied]);
    assert_eq!(Note::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holders_tokens_share_one_limit_and_others_keep_their_own(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let laptop = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let phone = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let grace = User::named("Grace")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    app.freeze_time();

    for token in [&laptop, &phone].into_iter().cycle().take(50) {
        rpc(&app, token, "ping", json!({})).await.assert_ok();
    }

    rpc(&app, &phone, "ping", json!({})).await.assert_status(429);
    rpc(&app, &grace, "ping", json!({})).await.assert_ok();

    Ok(())
}

fn keeping_thirty_days() -> Application {
    common::configure_with(|mcp| mcp.keep_log_for(30.days()).prune_daily_at("04:10")).create()
}

/// The package's pruning in the schedule, as `schedule:list --json` shows it.
async fn scheduled_pruning(app: &Application) -> laravel::Result<Option<Value>> {
    let listed = app.command("schedule:list --json").await;
    listed.assert_successful();
    let tasks: Vec<Value> = serde_json::from_str(listed.output().trim())?;

    Ok(tasks.into_iter().find(|task| {
        task["command"]
            .as_str()
            .is_some_and(|command| command.ends_with(" mcp-access:prune"))
    }))
}

#[laravel::test(app = common::create)]
async fn the_package_prunes_its_log_every_day_on_one_runner(app: Application) -> laravel::Result<()> {
    let pruning = scheduled_pruning(&app).await?.unwrap();

    assert_eq!(pruning["expression"], "41 3 * * *");
    assert_eq!(pruning["on_one_server"], true);

    Ok(())
}

#[laravel::test(app = keeping_thirty_days)]
async fn the_log_is_pruned_at_the_time_and_after_the_age_the_application_set(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    call(&app, &token, "notes_add", json!({ "body": "Milk" })).await;
    call(&app, &token, "notes_add", json!({ "body": "Eggs" })).await;
    let mut old = McpAction::query().order_by(McpAction::id.asc()).first_or_fail().await?;
    update!(old {
        created_at: laravel::now().minus(31.days()).timestamp()
    })
    .await?;

    app.command("mcp-access:prune").await.assert_successful();
    assert_eq!(McpAction::query().count().await?, 1);
    assert_eq!(scheduled_pruning(&app).await?.unwrap()["expression"], "10 4 * * *");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_scheduler_prunes_the_log_when_it_is_due(app: Application) -> laravel::Result<()> {
    app.travel_to((laravel::now() + 1.days()).in_tz("UTC")?.start_of_day()? + 3.hours() + 41.minutes());
    let token = User::named("Ada")
        .await?
        .token(&[Area::Notes], Access::ReadWrite)
        .await?;
    call(&app, &token, "notes_add", json!({ "body": "Milk" })).await;
    call(&app, &token, "notes_add", json!({ "body": "Eggs" })).await;
    let mut old = McpAction::query().order_by(McpAction::id.asc()).first_or_fail().await?;
    update!(old {
        created_at: laravel::now().minus(366.days()).timestamp()
    })
    .await?;

    app.command("schedule:run").await.assert_successful();

    let left = McpAction::query().get().await?;
    assert_eq!(left.len(), 1);
    assert_ne!(left[0].id, old.id);

    Ok(())
}

/// The test application at `https://app.example`, which also trusts `mcp.example.org`.
fn trusting_another_host() -> Application {
    common::configure_with(|provider| provider.trust_hosts(["mcp.example.org"]))
        .with_envs([("APP_URL", "https://app.example")])
        .create()
}

fn behind_a_proxy() -> Application {
    common::configure_with(|provider| provider)
        .with_envs([("APP_URL", "https://app.example")])
        .with_middleware(|middleware, _| {
            middleware.trust_proxies(["*"]);
        })
        .create()
}

/// A `ping` as a client sends it to the server it knows as `host`.
fn ping_at(app: &Application, host: &str, token: &str) -> laravel::testing::TestRequest {
    app.post("/mcp")
        .header("host", host)
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
}

/// A refusal before the request is authenticated: a JSON-RPC error for the request's `id`, as the endpoint's other
/// errors come.
fn turned_away(what: &str, id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": -32000, "message": format!("The MCP endpoint doesn't answer for this {what}.") },
    })
}

// A page on another site that points its name at the server (DNS rebinding) names that site in `Host`: it is refused
// before anything else, whatever token it brings, and a forwarded host changes nothing.
#[laravel::test(app = trusting_another_host)]
async fn only_the_applications_own_a_trusted_or_a_loopback_host_reaches_the_endpoint(
    app: Application,
) -> laravel::Result<()> {
    let token = User::named("Ada").await?.token(&[Area::Notes], Access::Read).await?;

    for host in ["app.example", "mcp.example.org", "localhost:8000", "127.0.0.1"] {
        ping_at(&app, host, &token).await.assert_ok();
    }
    for host in ["elsewhere.example", "sub.app.example"] {
        ping_at(&app, host, &token)
            .await
            .assert_forbidden()
            .assert_header("content-type", "application/json")
            .assert_exact_json(turned_away("host", &json!(1)));
    }
    app.post("/mcp")
        .header("host", "elsewhere.example")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body("{ not json")
        .await
        .assert_forbidden()
        .assert_exact_json(turned_away("host", &Value::Null));
    // Only an id the protocol allows comes back, text or a whole number within i64, as from the session itself.
    for (sent, answered) in [
        (json!("call-7"), json!("call-7")),
        (json!(i64::MIN), json!(i64::MIN)),
        (json!(i64::MAX), json!(i64::MAX)),
        (json!(u64::MAX), Value::Null),
        (json!({ "a": 1 }), Value::Null),
        (json!([1]), Value::Null),
        (json!(true), Value::Null),
        (json!(1.5), Value::Null),
    ] {
        app.post("/mcp")
            .header("host", "elsewhere.example")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2025-11-25")
            .json(json!({ "jsonrpc": "2.0", "id": sent, "method": "ping" }))
            .await
            .assert_forbidden()
            .assert_exact_json(turned_away("host", &answered));
    }
    ping_at(&app, "elsewhere.example", &token)
        .header("origin", "https://elsewhere.example")
        .await
        .assert_forbidden();
    ping_at(&app, "elsewhere.example", &token)
        .header("x-forwarded-host", "app.example")
        .await
        .assert_forbidden();
    app.post("/mcp")
        .header("host", "elsewhere.example")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_forbidden();

    Ok(())
}

// A proxy that asks the application by an internal name forwards the name the client used, as the framework reads it.
#[laravel::test(app = behind_a_proxy)]
async fn behind_a_trusted_proxy_the_forwarded_host_counts(app: Application) -> laravel::Result<()> {
    let token = User::named("Ada").await?.token(&[Area::Notes], Access::Read).await?;

    ping_at(&app, "app-internal:8000", &token)
        .header("x-forwarded-host", "app.example")
        .await
        .assert_ok();
    ping_at(&app, "app.example", &token)
        .header("x-forwarded-host", "elsewhere.example")
        .await
        .assert_forbidden();

    Ok(())
}

// A router that boots at its first request answers it with the boot's error: the client gets no more than a server
// error, and the text, which names the application's tools, stays in the log.
#[laravel::test]
async fn a_tool_declared_twice_shows_a_client_no_more_than_a_server_error() -> laravel::Result<()> {
    let app = common::configure_with(|_| {
        let tools: [Arc<dyn Tool<User>>; 2] = [Arc::new(ListNotes), Arc::new(ListNotes)];
        McpAccessServiceProvider::new(tools)
    })
    .with_env("APP_DEBUG", "false")
    .create();
    // The boot's error is what the framework logs, and the request below gets the answer of the same boot.
    let failed = app.boot().await.unwrap_err();
    assert!(
        format!("{failed:#}").contains("The MCP tool `notes_list` is declared twice."),
        "{failed:#}"
    );
    let request = Request::post("/mcp")
        .header(ACCEPT, "application/json")
        .body(Body::empty())?;

    let response = app.into_router().oneshot(request).await?;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = to_bytes(response.into_body(), usize::MAX).await?;
    assert_eq!(body, r#"{"message":"Server Error"}"#);

    Ok(())
}
