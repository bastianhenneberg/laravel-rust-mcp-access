//! An entrance of the application's own, `/agents/mcp`, for callers it checks itself: its own tools, never `401`, its
//! own limit, and the log naming the agent.

mod common;

use common::{Area, Note, User};
use laravel::axum::body::{Body, Bytes};
use laravel::axum::http;
use laravel::db::{self, Driver};
use laravel::feature;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Access, AreaState, McpAction, McpSettings, Origin, Outcome, ToolPanicked};
use serde_json::Value;
use tower::ServiceExt;

/// A request of an agent of `name`, as `user;principal;session;access` names it, as a client of 2025-06-18 sends it
/// after `initialize`.
async fn agent_rpc(app: &Application, agent: &str, method: &str, params: Value) -> TestResponse {
    app.post("/agents/mcp")
        .header("x-agent", agent)
        .header("mcp-protocol-version", "2025-06-18")
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }))
        .await
}

async fn agent_call(app: &Application, agent: &str, tool: &str, arguments: Value) -> Value {
    let response = agent_rpc(
        app,
        agent,
        "tools/call",
        json!({ "name": tool, "arguments": arguments }),
    )
    .await;
    response.assert_ok();
    response.json()
}

fn names(response: &TestResponse) -> Vec<String> {
    response.json()["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

const ADA: &str = "Ada;job:42;support;rw";

#[laravel::test(app = common::create)]
async fn a_caller_the_check_turns_away_gets_403_and_never_a_challenge(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;
    let initialize = json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "relay", "version": "1" } });

    for agent in [None, Some("Nobody;job:42;;rw"), Some("Ada;job:42")] {
        let mut request = app.post("/agents/mcp");
        if let Some(agent) = agent {
            request = request.header("x-agent", agent);
        }
        request
            .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "initialize", "params": initialize }))
            .await
            .assert_forbidden()
            .assert_header_missing("www-authenticate")
            .assert_json(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32000 } }));
    }
    // The same request at `/mcp`, without a token, is asked to sign in: the entrance is what keeps the challenge out.
    app.post("/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "initialize", "params": initialize }))
        .await
        .assert_status(401)
        .assert_header_present("www-authenticate");
    agent_rpc(&app, ADA, "initialize", initialize)
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "protocolVersion": "2025-06-18" } }));

    Ok(())
}

/// Requests that a caller the check lets in gets another answer for than `403`: a body that isn't JSON, a batch, a
/// version the server doesn't speak, a header that contradicts the body, and while MCP is switched off.
fn unlike_a_caller(app: &Application, agent: Option<&str>) -> Vec<laravel::testing::TestRequest> {
    let with = |request: laravel::testing::TestRequest| match agent {
        Some(agent) => request.header("x-agent", agent),
        None => request,
    };
    vec![
        with(app.post("/agents/mcp"))
            .header("content-type", "application/json")
            .body("{ not json"),
        with(app.post("/agents/mcp")).json(json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }])),
        with(app.post("/agents/mcp"))
            .header("mcp-protocol-version", "1999-01-01")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })),
        with(app.post("/agents/mcp"))
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/list")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })),
    ]
}

#[laravel::test(app = common::create)]
async fn the_check_comes_before_anything_reads_the_body(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    for request in unlike_a_caller(&app, None) {
        request
            .await
            .assert_forbidden()
            .assert_json(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32000 } }));
    }
    // A caller it lets in hears what is wrong with them.
    for request in unlike_a_caller(&app, Some(ADA)) {
        let answered = request.await;
        assert_eq!(answered.status(), 400, "{}", answered.text());
    }

    // Only a caller it lets in learns that MCP is switched off, and every caller is counted only once it is known.
    feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
    agent_rpc(&app, "Nobody;job:42;;rw", "ping", json!({}))
        .await
        .assert_forbidden();
    agent_rpc(&app, ADA, "ping", json!({})).await.assert_not_found();
    feature::activate(laravel_rust_mcp_access::endpoint).await?;
    for _ in 0..6 {
        agent_rpc(&app, "Nobody;job:42;fresh;rw", "ping", json!({}))
            .await
            .assert_forbidden();
    }
    agent_rpc(&app, "Ada;job:42;fresh;rw", "ping", json!({}))
        .await
        .assert_ok()
        .assert_json(json!({ "id": 7, "result": {} }));

    // Before the check, only the host and the size of the body count.
    app.post("/agents/mcp")
        .header("host", "elsewhere.example")
        .header("x-agent", ADA)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_forbidden()
        .assert_json(json!({ "id": null, "error": { "message": "The MCP endpoint doesn't answer for this host." } }));
    app.post("/agents/mcp")
        .header("content-type", "application/json")
        .body(format!("\"{}\"", "x".repeat(300 * 1024)))
        .await
        .assert_status(413);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_check_that_fails_turns_the_caller_away_without_a_challenge(app: Application) -> laravel::Result<()> {
    User::named("Broken").await?;
    User::named("Ada").await?;

    agent_rpc(&app, "Broken;job:42;;rw", "tools/list", json!({}))
        .await
        .assert_forbidden()
        .assert_header_missing("www-authenticate");
    app.post("/faulty/mcp")
        .header("x-agent", ADA)
        .header("x-check", "panic")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_forbidden();
    // A check that takes longer than the entrance waits doesn't know the caller either.
    app.post("/hasty/mcp")
        .header("x-agent", ADA)
        .header("x-check", "slow")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_forbidden();

    Ok(())
}

/// A request of Ada's agent at `path`.
async fn ada_rpc(app: &Application, path: &'static str, method: &str, params: Value) -> TestResponse {
    app.post(path)
        .header("x-agent", ADA)
        .header("mcp-protocol-version", "2025-06-18")
        .json(json!({ "jsonrpc": "2.0", "id": 9, "method": method, "params": params }))
        .await
}

#[laravel::test(app = common::create)]
async fn a_call_past_the_time_limit_is_asked_to_try_again_and_changes_nothing(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    let called = ada_rpc(
        &app,
        "/hasty/mcp",
        "tools/call",
        json!({ "name": "notes_add_slowly", "arguments": { "body": "Milk" } }),
    )
    .await;
    called.assert_ok().assert_json(json!({
        "id": 9,
        "result": {
            "isError": true,
            "content": [{ "type": "text", "text": "[mcp-access.took_too_long] That took too long. Try again." }],
        },
    }));
    assert_eq!(Note::query().count().await?, 0);
    assert_eq!(McpAction::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_body_that_never_arrives_is_turned_away_at_the_time_limit(app: Application) -> laravel::Result<()> {
    let stalled = laravel::stream::once(std::future::pending::<std::io::Result<Bytes>>());
    let request = http::Request::post("/hasty/mcp")
        .header("host", "localhost")
        .header("x-agent", ADA)
        .body(Body::from_stream(stalled))?;

    let response = app.into_router().oneshot(request).await?;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    Ok(())
}

/// The test application whose API routes time out after 100 milliseconds, before the entrance in a hurry does.
fn impatient() -> Application {
    common::configure_within(
        |provider| provider,
        common::api_tokens(),
        common::usual_tools,
        Some(laravel::http::middleware::Timeout::after(100.milliseconds())),
    )
    .refresh_database()
    .create()
}

#[laravel::test(app = impatient)]
async fn the_applications_own_time_limit_gives_way_to_the_entrances(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    ada_rpc(
        &app,
        "/hasty/mcp",
        "tools/call",
        json!({ "name": "notes_add_slowly", "arguments": { "body": "Milk" } }),
    )
    .await
    .assert_ok()
    .assert_json(json!({ "result": { "isError": true } }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_writing_call_that_panics_changes_nothing_and_is_logged_as_failed(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    ada_rpc(
        &app,
        "/faulty/mcp",
        "tools/call",
        json!({ "name": "notes_add_then_panic", "arguments": { "body": "Milk" } }),
    )
    .await
    .assert_ok()
    .assert_reported::<ToolPanicked>()
    .assert_json(json!({
        "id": 9,
        "result": {
            "isError": true,
            "content": [{ "type": "text", "text": "[mcp-access.failed] Something went wrong." }],
        },
    }));

    assert_eq!(Note::query().count().await?, 0);
    let logged = McpAction::query().get().await?;
    assert_eq!(logged.len(), 1, "the log has no gap");
    assert_eq!(logged[0].tool, "notes_add_then_panic");
    assert_eq!(logged[0].outcome, Outcome::Failed);
    assert!(matches!(logged[0].origin(), Origin::Agent { principal, .. } if principal == "job:42"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_that_panics_answers_in_the_protocols_words(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    ada_rpc(
        &app,
        "/faulty/mcp",
        "tools/call",
        json!({ "name": "notes_panic", "arguments": {} }),
    )
    .await
    .assert_ok()
    .assert_json(json!({
        "id": 9,
        "result": {
            "isError": true,
            "content": [{ "type": "text", "text": "[mcp-access.failed] Something went wrong." }],
        },
    }));
    ada_rpc(&app, "/faulty/mcp", "ping", json!({}))
        .await
        .assert_ok()
        .assert_json(json!({ "id": 9, "result": {} }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_check_reads_the_body_as_it_came(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;
    let body = "{ \"jsonrpc\": \"2.0\",  \"id\": 7, \"method\": \"ping\" }\n";
    let sent = |signed: &'static str| {
        app.post("/agents/mcp")
            .header("x-agent", ADA)
            .header("x-signed", signed)
            .header("content-type", "application/json")
            .body(body)
    };

    sent(body.trim_end()).await.assert_forbidden();
    sent("{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}")
        .await
        .assert_forbidden();
    // A header can't end in a line break: the body's own is cut off in the header the test sends, so it is sent as it
    // came with it.
    let exact = app
        .post("/agents/mcp")
        .header("x-agent", ADA)
        .header("x-signed", body.trim_end())
        .header("content-type", "application/json")
        .body(body.trim_end())
        .await;
    exact.assert_ok().assert_json(json!({ "id": 7, "result": {} }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_entrance_offers_its_own_tools_and_mcp_its_own(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let mut olga = User::named("Olga").await?;
    update!(olga { is_admin: true }).await?;
    User::named("Shy").await?;

    assert_eq!(
        names(&agent_rpc(&app, ADA, "tools/list", json!({})).await),
        ["notes_list", "notes_add", "notes_suggest"]
    );
    assert_eq!(
        names(&agent_rpc(&app, "Olga;person;;rw", "tools/list", json!({})).await),
        ["notes_list", "notes_add", "notes_suggest", "admin_users_count"]
    );
    // Only what reads, for an agent that may only read; nothing of the notes for Shy, who keeps agents out of them.
    assert_eq!(
        names(&agent_rpc(&app, "Ada;person;;r", "tools/list", json!({})).await),
        ["notes_list"]
    );
    assert_eq!(
        names(&agent_rpc(&app, "Shy;person;;rw", "tools/list", json!({})).await),
        Vec::<String>::new()
    );

    // `/mcp` lists its own tools, without the entrance's.
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let listed = app
        .post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await;
    assert_eq!(names(&listed), ["notes_list", "notes_add"]);
    // And a tool of `/mcp` alone isn't there at the entrance, even for an administrator.
    agent_rpc(
        &app,
        "Olga;person;;rw",
        "tools/call",
        json!({ "name": "admin_request_shown", "arguments": {} }),
    )
    .await
    .assert_ok()
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: admin_request_shown" } }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tool_the_caller_may_not_use_now_answers_in_the_entrances_words(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;
    User::named("Quiet").await?;
    User::named("Shy").await?;

    let closed = agent_call(&app, ADA, "admin_users_count", json!({})).await;
    assert_eq!(closed["result"]["isError"], json!(true));
    assert_eq!(
        closed["result"]["content"][0]["text"],
        json!("Admin isn't open to agents. Switch it on under Settings.")
    );
    let kept_out = agent_call(&app, "Shy;person;;rw", "notes_list", json!({})).await;
    assert_eq!(
        kept_out["result"]["content"][0]["text"],
        json!("Notes isn't open to agents. Switch it on under Settings.")
    );
    // A tool that writes, for an agent that may only read: the entrance's words, and no `403` asking to sign in again.
    let reading = agent_rpc(
        &app,
        "Ada;person;;r",
        "tools/call",
        json!({ "name": "notes_add", "arguments": { "body": "Milk" } }),
    )
    .await;
    reading.assert_ok().assert_header_missing("www-authenticate");
    assert_eq!(reading.json()["result"]["isError"], json!(true));
    assert_eq!(Note::query().count().await?, 0);

    // Without words of the entrance, as a tool that isn't there.
    agent_rpc(
        &app,
        "Quiet;person;;rw",
        "tools/call",
        json!({ "name": "admin_users_count", "arguments": {} }),
    )
    .await
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: admin_users_count" } }));
    // An area switched to reading for everyone reads for agents too, and what writes there gets the entrance's words.
    McpSettings::current()
        .await?
        .with_state(Area::Notes, AreaState::ReadOnly)
        .save()
        .await?;
    assert_eq!(
        names(&agent_rpc(&app, ADA, "tools/list", json!({})).await),
        ["notes_list"]
    );
    let read_only = agent_call(&app, ADA, "notes_add", json!({ "body": "Milk" })).await;
    assert_eq!(
        read_only["result"]["content"][0]["text"],
        json!("Notes isn't open to agents. Switch it on under Settings.")
    );
    // With MCP switched off, the entrance is gone as `/mcp` is.
    feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
    agent_rpc(&app, ADA, "tools/list", json!({})).await.assert_not_found();
    assert_eq!(Note::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_call_that_writes_is_logged_as_the_agent_and_a_suggestion_as_suggested(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    let added = agent_call(&app, ADA, "notes_add", json!({ "body": "Milk" })).await;
    assert_eq!(added["result"]["isError"], json!(false));
    let suggested = agent_call(&app, "Ada;order:7;;rw", "notes_suggest", json!({ "body": "Eggs" })).await;
    assert_eq!(suggested["result"]["isError"], json!(false));
    let invalid = agent_call(
        &app,
        ADA,
        "notes_add",
        json!({ "body": "far more than twenty characters" }),
    )
    .await;
    assert_eq!(invalid["result"]["isError"], json!(true));
    agent_call(&app, ADA, "notes_list", json!({})).await;

    let bodies: Vec<String> = Note::query().get().await?.into_iter().map(|note| note.body).collect();
    assert_eq!(bodies, ["Milk", "suggested: Eggs"]);
    let logged: Vec<(String, Outcome, Origin, i64)> = McpAction::query()
        .order_by(McpAction::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|action| (action.tool.clone(), action.outcome, action.origin(), action.holder_id))
        .collect();
    let job = Origin::Agent {
        principal: "job:42".to_owned(),
        session: Some("support".to_owned()),
    };
    assert_eq!(
        logged,
        [
            ("notes_add".to_owned(), Outcome::Done, job.clone(), ada.id),
            (
                "notes_suggest".to_owned(),
                Outcome::Suggested,
                Origin::Agent {
                    principal: "order:7".to_owned(),
                    session: None
                },
                ada.id
            ),
            ("notes_add".to_owned(), Outcome::Invalid, job, ada.id),
        ]
    );
    // The log's page names the agent where it names a token.
    app.get("/oversight/mcp/actions")
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_ok()
        .assert_json_path("actions.0.outcome", "invalid")
        .assert_json_path("actions.0.agent", "job:42")
        .assert_json_path("actions.0.session", "support")
        .assert_json_path("actions.0.token", "")
        .assert_json_path("actions.0.via_browser", false)
        .assert_json_path("actions.1.outcome", "suggested")
        .assert_json_path("actions.1.session", Value::Null);
    app.command("mcp-access:log")
        .await
        .assert_successful()
        .assert_output_contains("(agent: job:42, support)")
        .assert_output_contains("(agent: order:7)")
        .assert_output_contains("suggested");

    Ok(())
}

#[laravel::test(app = common::create)]
#[expect(clippy::print_stderr, reason = "a test that runs nothing on this database says so")]
async fn a_call_run_again_after_a_conflict_is_logged_by_what_its_last_attempt_did(
    app: Application,
) -> laravel::Result<()> {
    if db::default_connection()?.driver() != Driver::Postgres {
        eprintln!("skipped except on Postgres: only there the tool can raise a conflict in the test's transaction");
        return Ok(());
    }
    User::named("Ada").await?;

    let added = agent_call(&app, ADA, "notes_suggest", json!({ "body": "Retried" })).await;
    assert_eq!(added["result"]["isError"], json!(false), "{added}");

    let bodies: Vec<String> = Note::query().get().await?.into_iter().map(|note| note.body).collect();
    assert_eq!(bodies, ["Retried"]);
    let outcomes: Vec<Outcome> = McpAction::query()
        .get()
        .await?
        .into_iter()
        .map(|action| action.outcome)
        .collect();
    assert_eq!(outcomes, [Outcome::Done]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_principal_or_session_too_long_for_the_log_is_kept_shortened(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;
    let principal = "x".repeat(300);
    let session = "y".repeat(300);

    agent_call(
        &app,
        &format!("Ada;{principal};{session};rw"),
        "notes_add",
        json!({ "body": "Milk" }),
    )
    .await;

    let Origin::Agent {
        principal: kept,
        session: kept_session,
    } = McpAction::query().first().await?.or_abort(404)?.origin()
    else {
        panic!("logged as the agent's");
    };
    assert_eq!(kept, "x".repeat(256));
    assert_eq!(kept_session, Some("y".repeat(255)));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_error_of_the_application_after_the_check_answers_in_the_protocols_words(
    app: Application,
) -> laravel::Result<()> {
    for name in ["Unsure", "Busy"] {
        User::named(name).await?;
        let agent = format!("{name};job:42;support;rw");

        agent_rpc(
            &app,
            &agent,
            "tools/call",
            json!({ "name": "notes_list", "arguments": {} }),
        )
        .await
        .assert_ok()
        .assert_header_missing("www-authenticate")
        .assert_header_missing("retry-after")
        .assert_json(json!({
            "id": 7,
            "result": {
                "isError": true,
                "content": [{ "type": "text", "text": "[mcp-access.failed] Something went wrong." }],
            },
        }));
        agent_rpc(&app, &agent, "tools/list", json!({}))
            .await
            .assert_ok()
            .assert_header_missing("www-authenticate")
            .assert_json(json!({
                "id": 7,
                "error": { "code": -32000, "message": "[mcp-access.failed] Something went wrong." },
            }));
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_limit_counts_each_session_apart_and_answers_with_200(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for _ in 0..4 {
        agent_call(&app, ADA, "notes_list", json!({})).await;
    }
    let slowed = agent_call(&app, ADA, "notes_list", json!({})).await;
    assert_eq!(slowed["result"]["isError"], json!(true));
    assert!(
        slowed["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("[mcp-access.try_again_in] Too many attempts. Try again in")),
        "{slowed}"
    );
    assert!(
        slowed["result"]["structuredContent"]["retryAfter"]
            .as_u64()
            .is_some_and(|seconds| seconds >= 1)
    );
    let ping = agent_rpc(&app, ADA, "ping", json!({})).await;
    ping.assert_ok()
        .assert_header_missing("retry-after")
        .assert_json(json!({ "id": 7, "error": { "code": -32000 } }));

    // Another session of the same holder, another holder's session of the same name, and `/mcp` with a token of hers,
    // count apart.
    agent_call(&app, "Ada;job:42;other;rw", "notes_list", json!({})).await["result"]["isError"]
        .as_bool()
        .filter(|is_error| !is_error)
        .expect("the other session isn't slowed down");
    User::named("Bea").await?;
    agent_call(&app, "Bea;job:42;support;rw", "notes_list", json!({})).await["result"]["isError"]
        .as_bool()
        .filter(|is_error| !is_error)
        .expect("another holder's session of the same name isn't slowed down");
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_entrance_takes_no_other_method_and_answers_only_its_hosts(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    app.get("/agents/mcp").header("x-agent", ADA).await.assert_status(405);
    app.delete("/agents/mcp")
        .header("x-agent", ADA)
        .await
        .assert_status(405);
    app.post("/agents/mcp")
        .header("x-agent", ADA)
        .header("host", "elsewhere.example")
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "ping" }))
        .await
        .assert_forbidden()
        .assert_header_missing("www-authenticate");
    app.post("/agents/mcp")
        .header("x-agent", ADA)
        .header("content-type", "application/json")
        .body(format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\",\"pad\":\"{}\"}}",
            "x".repeat(300 * 1024)
        ))
        .await
        .assert_status(413);
    // A client that leaves its version out after `initialize` is answered in the oldest version the server speaks.
    app.post("/agents/mcp")
        .header("x-agent", ADA)
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" }))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_new_mcp_session_id_each_time_still_reaches_the_limit(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    for attempt in 0..5 {
        let answered = app
            .post("/agents/mcp")
            .header("x-agent", ADA)
            .header("mcp-protocol-version", "2025-06-18")
            .header("mcp-session-id", format!("chosen-{attempt}"))
            .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "ping" }))
            .await;
        answered.assert_ok();
        if attempt == 4 {
            answered.assert_json(json!({ "id": 7, "error": { "code": -32000 } }));
        } else {
            answered.assert_json(json!({ "id": 7, "result": {} }));
        }
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn while_switched_off_an_unknown_caller_with_a_wrong_body_gets_only_403(app: Application) -> laravel::Result<()> {
    feature::deactivate(laravel_rust_mcp_access::endpoint).await?;

    let requests = vec![
        app.post("/agents/mcp")
            .header("content-type", "application/json")
            .body("{ not json"),
        app.post("/agents/mcp")
            .json(json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }])),
        app.post("/agents/mcp")
            .header("x-agent", "Nobody;person;;rw")
            .header("mcp-protocol-version", "1999-01-01")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })),
        app.post("/agents/mcp")
            .header("content-type", "text/plain")
            .body([0xff_u8, 0xfe, 0x00].to_vec()),
    ];
    for request in requests {
        request
            .await
            .assert_forbidden()
            .assert_header_missing("www-authenticate")
            .assert_json(json!({ "id": null, "error": { "code": -32000 } }));
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_batch_of_a_known_caller_runs_nothing(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;
    let call = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "notes_add", "arguments": { "body": "Milk" } },
    });

    app.post("/agents/mcp")
        .header("x-agent", ADA)
        .header("mcp-protocol-version", "2025-06-18")
        .json(json!([call.clone(), call]))
        .await
        .assert_status(400);
    assert_eq!(Note::query().count().await?, 0);
    assert_eq!(McpAction::query().count().await?, 0);

    Ok(())
}

const PING: &str = r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#;
const BROKEN: &str = r#"{"jsonrpc":"2.0","id":7,"#;

/// The same bytes under each `Content-Type` a client or a proxy on the way may give them, none of which a signature
/// covers.
const TYPED: [(&str, &str); 6] = [
    ("application/json", PING),
    ("text/plain", PING),
    ("application/x-www-form-urlencoded", PING),
    ("multipart/form-data; boundary=x", PING),
    ("application/json", BROKEN),
    ("text/plain", BROKEN),
];

async fn typed(app: &Application, agent: &str, signed: &str, content_type: &str, body: &'static str) -> TestResponse {
    app.post("/agents/mcp")
        .header("x-agent", agent)
        .header("x-signed", signed)
        .header("mcp-protocol-version", "2025-06-18")
        .header("content-type", content_type)
        .header("x-typed", content_type)
        .body(body)
        .await
}

#[laravel::test(app = common::create)]
async fn the_check_sees_every_content_type_a_request_came_with(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    let request = http::Request::post("/agents/mcp")
        .header("host", "localhost")
        .header("x-agent", ADA)
        .header("x-typed", "application/json, text/plain")
        .header("content-type", "application/json")
        .header("content-type", "text/plain")
        .body(Body::from(PING))?;
    let response = app.into_router().oneshot(request).await?;

    assert_eq!(response.status(), StatusCode::OK);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_body_over_the_limit_gets_413_whatever_its_type_says(app: Application) -> laravel::Result<()> {
    for (content_type, _) in TYPED {
        app.post("/agents/mcp")
            .header("content-type", content_type)
            .body(" ".repeat(256 * 1024 + 1))
            .await
            .assert_status(413);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_check_sees_the_bytes_that_came_whatever_their_type_says(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    for (pair, (content_type, body)) in TYPED.into_iter().enumerate() {
        // Each pair in a session of its own, below the entrance's limit.
        let ada = format!("Ada;job:42;pair-{pair};rw");
        let answered = typed(&app, &ada, body, content_type, body).await;
        if body == PING {
            answered.assert_ok().assert_json(json!({ "id": 7, "result": {} }));
        } else {
            answered
                .assert_status(400)
                .assert_json(json!({ "id": null, "error": { "code": -32700 } }));
        }
        // Bytes other than the signed ones, or a caller it doesn't know, are turned away under every type alike.
        typed(&app, &ada, "something else", content_type, body)
            .await
            .assert_forbidden();
        typed(&app, "Nobody;job:42;;rw", body, content_type, body)
            .await
            .assert_forbidden();
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn mcp_reads_a_body_by_its_type_as_before(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::Read).await?;

    for (content_type, body) in TYPED {
        let answered = app
            .post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2025-06-18")
            .header("content-type", content_type)
            .body(body)
            .await;
        if body == PING && !content_type.starts_with("multipart/") {
            answered.assert_ok().assert_json(json!({ "id": 7, "result": {} }));
        } else {
            answered
                .assert_status(400)
                .assert_json(json!({ "id": null, "error": { "code": -32700 } }));
        }
    }

    Ok(())
}
