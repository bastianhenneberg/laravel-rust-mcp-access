//! `current_caller()`: who calls over MCP, for code that gets only the account. It names the token at `/mcp` and the
//! agent at an entrance, also in a task the tool spawns and in the holder's `may_reach`, keeps two requests at the same
//! time apart, is `None` in the browser, and a call that panics or runs out of time leaves nothing behind.

#[expect(
    dead_code,
    reason = "this binary builds an application with tools of its own and needs few of the shared helpers"
)]
mod common;

use std::sync::Arc;

use common::{Area, CountUsers, User};
use laravel::http::{Next, middleware};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Access, Called, CurrentCaller, Effect, McpRequest, Tool, current_caller};
use serde_json::{Map, Value};

/// Who calls, as the tests read it.
fn described(caller: Option<CurrentCaller>) -> String {
    match caller {
        Some(CurrentCaller::Token(token)) => format!("the token {}", token.name),
        Some(CurrentCaller::Agent(agent)) => format!("an agent for {}", agent.principal()),
        None => "nobody".to_owned(),
    }
}

impl User {
    /// A super admin's powers, as the guide keeps them from agents, for the administrators here.
    async fn has_super_powers(&self) -> bool {
        self.is_admin && !matches!(current_caller().await, Some(CurrentCaller::Agent(_)))
    }
}

/// Answers who calls: when it starts, in a task it spawns, and after a pause in which another call may run, and
/// whether its holder has a super admin's powers.
struct WhoCalls;

impl Tool<User> for WhoCalls {
    fn name(&self) -> &'static str {
        "notes_who_calls"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Says who calls.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        common::no_arguments()
    }

    fn call<'a>(&'a self, user: &'a User, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let first = described(current_caller().await);
            let spawned = laravel::task::spawn(async { described(current_caller().await) }).await?;
            laravel::task::sleep(200.milliseconds()).await;
            let last = described(current_caller().await);
            let super_powers = user.has_super_powers().await;

            Ok(json!({ "first": first, "spawned": spawned, "last": last, "super_powers": super_powers }))
        })
    }
}

fn tools() -> Vec<Arc<dyn Tool<User>>> {
    vec![Arc::new(WhoCalls), Arc::new(CountUsers)]
}

/// Who calls, as a page in the browser asks.
async fn caller_in_the_browser() -> Json<Value> {
    Json(json!({ "caller": described(current_caller().await) }))
}

/// Names in `x-caller` who called, as the request's middleware sees it once the answer is there.
#[middleware]
async fn name_the_caller(request: Request, next: Next) -> Response {
    let response = next.run(request).await;

    response.with_header("x-caller", described(current_caller().await))
}

fn with_tools_that_ask() -> Application {
    let _ = common::RACERS_TOOLS.set(tools);
    common::configure_with_tools(|provider| provider, common::api_tokens(), tools)
        .refresh_database()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/caller", caller_in_the_browser);
            });
        })
        .with_middleware(|middleware, _| {
            middleware.api(|api| {
                api.append(name_the_caller);
            });
        })
        .create()
}

/// A call of `tool` by the agent `agent` (`user;principal;session;access`) at `/{entrance}/mcp`.
async fn agent_call(app: &Application, entrance: &str, agent: &str, tool: &str) -> TestResponse {
    app.post(format!("/{entrance}/mcp"))
        .header("x-agent", agent)
        .header("mcp-protocol-version", "2025-06-18")
        .json(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": tool, "arguments": {} },
        }))
        .await
}

async fn token_call(app: &Application, token: &str, method: &str, params: Value) -> TestResponse {
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2025-06-18")
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }))
        .await
}

async fn agent_list(app: &Application, agent: &str) -> TestResponse {
    app.post("/racers/mcp")
        .header("x-agent", agent)
        .header("mcp-protocol-version", "2025-06-18")
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list", "params": {} }))
        .await
}

fn names(response: &TestResponse) -> Vec<String> {
    response.json()["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

async fn browser_sees_nobody(app: &Application) {
    app.get("/caller")
        .await
        .assert_ok()
        .assert_json(json!({ "caller": "nobody" }));
}

#[laravel::test(app = with_tools_that_ask)]
async fn an_agent_is_named_through_its_call_and_a_spawned_task_and_loses_the_powers(
    app: Application,
) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    agent_call(&app, "racers", "Ada;job:42;support;rw", "notes_who_calls")
        .await
        .assert_ok()
        .assert_json(json!({
            "result": {
                "isError": false,
                "structuredContent": {
                    "first": "an agent for job:42",
                    "spawned": "an agent for job:42",
                    "last": "an agent for job:42",
                    "super_powers": false,
                },
            },
        }));
    browser_sees_nobody(&app).await;

    Ok(())
}

#[laravel::test(app = with_tools_that_ask)]
async fn a_token_is_named_at_mcp_and_keeps_the_powers(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let token = ada.token(&[Area::Notes], Access::Read).await?;

    token_call(
        &app,
        &token,
        "tools/call",
        json!({ "name": "notes_who_calls", "arguments": {} }),
    )
    .await
    .assert_ok()
    .assert_json(json!({
        "result": {
            "isError": false,
            "structuredContent": {
                "first": "the token Laptop",
                "spawned": "the token Laptop",
                "last": "the token Laptop",
                "super_powers": true,
            },
        },
    }));
    browser_sees_nobody(&app).await;
    assert!(current_caller().await.is_none(), "the test itself is no MCP call");

    Ok(())
}

#[laravel::test(app = with_tools_that_ask)]
async fn two_calls_at_the_same_time_keep_their_callers_apart(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;
    User::named("Bob").await?;

    let (ada, bob) = Box::pin(async {
        laravel::task::join!(
            agent_call(&app, "racers", "Ada;job:1;;r", "notes_who_calls"),
            agent_call(&app, "racers", "Bob;job:2;;r", "notes_who_calls"),
        )
    })
    .await;

    for (answered, principal) in [(ada, "job:1"), (bob, "job:2")] {
        let named = format!("an agent for {principal}");
        answered.assert_ok().assert_json(json!({
            "result": { "structuredContent": { "first": named, "spawned": named, "last": named } },
        }));
    }

    Ok(())
}

#[laravel::test(app = with_tools_that_ask)]
async fn the_holders_may_reach_knows_the_agent(app: Application) -> laravel::Result<()> {
    let mut wary = User::named("Wary").await?;
    update!(wary { is_admin: true }).await?;
    let token = wary.token(&[Area::Notes, Area::Admin], Access::Read).await?;

    let by_agent = agent_list(&app, "Wary;job:42;;r").await;
    by_agent.assert_ok();
    assert_eq!(names(&by_agent), ["notes_who_calls"]);
    let by_token = token_call(&app, &token, "tools/list", json!({})).await;
    by_token.assert_ok();
    assert_eq!(names(&by_token), ["notes_who_calls", "admin_users_count"]);

    Ok(())
}

#[laravel::test(app = with_tools_that_ask)]
async fn a_call_that_panics_or_runs_out_of_time_leaves_no_caller_behind(app: Application) -> laravel::Result<()> {
    User::named("Ada").await?;

    agent_call(&app, "faulty", "Ada;job:42;;rw", "notes_panic")
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "isError": true } }));
    browser_sees_nobody(&app).await;
    agent_call(&app, "hasty", "Ada;job:43;;rw", "notes_add_slowly")
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "isError": true } }));
    browser_sees_nobody(&app).await;
    agent_call(&app, "racers", "Ada;job:44;;r", "notes_who_calls")
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "structuredContent": { "first": "an agent for job:44" } } }));

    Ok(())
}

#[laravel::test(app = with_tools_that_ask)]
async fn whoever_is_turned_away_is_no_caller(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::Read).await?;

    for unknown in ["Nobody;job:42;;r", "Broken;job:42;;r"] {
        agent_list(&app, unknown)
            .await
            .assert_status(403)
            .assert_header("x-caller", "nobody");
    }
    token_call(&app, "1|wrong", "tools/list", json!({}))
        .await
        .assert_status(401)
        .assert_header("x-caller", "nobody");
    token_call(&app, &token, "tools/list", json!({}))
        .await
        .assert_ok()
        .assert_header("x-caller", "the token Laptop");

    Ok(())
}
