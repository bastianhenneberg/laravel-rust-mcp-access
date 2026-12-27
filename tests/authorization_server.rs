mod common;

use common::{Area, Note, User};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{Ability, HasApiTokens};
use laravel_rust_mcp_access::{Access, AreaState, McpAction, McpArea, McpSettings, WRITE, resource};
use laravel_rust_oauth::OAuthServiceProvider;
use serde_json::Value;

const ISSUER: &str = "https://auth.example.com";

fn authorized() -> Application {
    common::configure_with(|provider| provider.authorized_by(ISSUER)).create()
}

async fn list_tools(app: &Application, token: Option<&str>) -> TestResponse {
    let mut request = app.post("/mcp").header("mcp-protocol-version", "2025-11-25");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }

    request
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .await
}

/// The application at `https://app.example`, whose endpoint clients also reach as `mcp.example.org`.
fn authorized_on_two_hosts() -> Application {
    common::configure_with(|provider| provider.authorized_by(ISSUER).trust_hosts(["mcp.example.org"]))
        .with_envs([("APP_URL", "https://app.example")])
        .create()
}

/// The application at `https://app.example` with its own authorization server, whose tenants are its subdomains.
fn authorized_here_for_tenants() -> Application {
    common::configure_with(|provider| provider.authorized_here().trust_hosts(["*.tenants.example"]))
        .with_envs([("APP_URL", "https://app.example")])
        .with_providers(|providers| {
            providers.add(
                OAuthServiceProvider::new::<User>(resource)
                    .scopes([Area::Notes.ability(), WRITE])
                    .trust_hosts(["*.tenants.example"]),
            );
        })
        .with_routing(|routing, _| {
            routing.api(laravel_rust_oauth::client_routes);
            routing.web(laravel_rust_oauth::routes);
        })
        .create()
}

/// What the endpoint's metadata says for a request to `host`: its resource and its authorization server.
async fn described_under(app: &Application, headers: &[(&str, &str)]) -> (String, String) {
    let mut request = app.get("/.well-known/oauth-protected-resource/mcp");
    for (name, value) in headers {
        request = request.header(name, *value);
    }
    let metadata = request.await.assert_ok().json();

    (
        metadata["resource"].as_str().unwrap_or_default().to_owned(),
        metadata["authorization_servers"][0]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    )
}

// With the application's own authorization server, a tenant's host is a resource of its own, written one way, and a
// token bound to it works there and nowhere else.
#[laravel::test(app = authorized_here_for_tenants)]
async fn under_a_trusted_host_the_endpoint_is_that_hosts_resource(app: Application) -> laravel::Result<()> {
    let tenant = (
        "https://a.tenants.example/mcp".to_owned(),
        "https://a.tenants.example".to_owned(),
    );
    for written in [
        "a.tenants.example",
        "A.Tenants.Example",
        "a.tenants.example.",
        "a.tenants.example:443",
    ] {
        assert_eq!(described_under(&app, &[("host", written)]).await, tenant, "{written}");
    }
    assert_eq!(
        described_under(&app, &[("host", "a.tenants.example:8443")]).await,
        (
            "https://a.tenants.example:8443/mcp".to_owned(),
            "https://a.tenants.example:8443".to_owned()
        )
    );

    let ada = User::named("Ada").await?;
    let issue = async |resource: &str| -> laravel::Result<String> {
        let token = ada
            .create_token("Agent")
            .abilities([Area::Notes.ability()])
            .for_resource(resource)
            .expires_in_minutes(60)
            .await?;
        Ok(token.plain_text_token.expose().to_owned())
    };
    let ping = |host: &'static str, token: String| {
        app.post("/mcp")
            .header("host", host)
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2025-11-25")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
    };
    let for_the_tenant = issue("https://a.tenants.example/mcp").await?;
    ping("a.tenants.example", for_the_tenant.clone()).await.assert_ok();
    ping("app.example", for_the_tenant).await.assert_unauthorized();
    ping("a.tenants.example", issue("https://app.example/mcp").await?)
        .await
        .assert_unauthorized()
        .assert_header(
            "www-authenticate",
            r#"Bearer error="invalid_token", resource_metadata="https://a.tenants.example/.well-known/oauth-protected-resource/mcp", scope="notes""#,
        );

    Ok(())
}

// A host becomes part of a resource only once the application trusts it: for every other one, and for a forwarded
// host from a proxy it doesn't trust, the endpoint is APP_URL's.
#[laravel::test(app = authorized_here_for_tenants)]
async fn any_other_host_finds_app_urls_resource(app: Application) -> laravel::Result<()> {
    let own = ("https://app.example/mcp".to_owned(), "https://app.example".to_owned());
    for host in [
        "app.example",
        "app.example:8443",
        "localhost",
        "evil.example",
        "tenants.example",
        ".tenants.example",
        "eviltenants.example",
        "a.tenants.example.evil.example",
    ] {
        assert_eq!(described_under(&app, &[("host", host)]).await, own, "{host}");
    }
    assert_eq!(
        described_under(&app, &[("x-forwarded-host", "a.tenants.example")]).await,
        own,
        "a forwarded host counts only from a trusted proxy"
    );

    Ok(())
}

// A client compares the issuer the endpoint names with the one the authorization server describes itself as (RFC
// 8414 §3.3), and asks it for the endpoint's resource (RFC 8707): both name the same under every host.
#[laravel::test(app = authorized_here_for_tenants)]
async fn the_authorization_server_and_the_endpoint_name_one_issuer_under_every_host(
    app: Application,
) -> laravel::Result<()> {
    for host in [
        "a.tenants.example",
        "A.Tenants.Example.",
        "a.tenants.example:443",
        "a.tenants.example:8443",
        "app.example",
        "evil.example",
        ".tenants.example",
    ] {
        let server = app
            .get("/.well-known/oauth-authorization-server")
            .header("host", host)
            .await
            .assert_ok()
            .json();
        let issuer = server["issuer"].as_str().unwrap_or_default();

        let (endpoint, authorization_server) = described_under(&app, &[("host", host)]).await;
        assert_eq!(authorization_server, issuer, "{host}");
        assert_eq!(endpoint, resource(issuer), "{host}");
    }

    Ok(())
}

// The resource is APP_URL's whatever host a request names: a token bound to the other name, which only that name's
// requests would have counted as this endpoint's, works nowhere.
#[laravel::test(app = authorized_on_two_hosts)]
async fn the_resource_is_app_urls_whatever_host_a_request_names(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issue = async |resource: &str| -> laravel::Result<String> {
        let token = ada
            .create_token("Agent")
            .abilities([Area::Notes.ability()])
            .for_resource(resource)
            .expires_in_minutes(60)
            .await?;
        Ok(token.plain_text_token.expose().to_owned())
    };
    let at = |token: &str| {
        app.post("/mcp")
            .header("host", "mcp.example.org")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2025-11-25")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
    };

    assert_eq!(resource("https://app.example/"), "https://app.example/mcp");
    at(&issue("https://app.example/mcp").await?).await.assert_ok();
    at(&issue("https://mcp.example.org/mcp").await?)
        .await
        .assert_unauthorized()
        .assert_header(
            "www-authenticate",
            r#"Bearer error="invalid_token", resource_metadata="https://app.example/.well-known/oauth-protected-resource/mcp", scope="notes""#,
        );
    app.get("/.well-known/oauth-protected-resource/mcp")
        .header("host", "mcp.example.org")
        .await
        .assert_ok()
        .assert_json(json!({ "resource": "https://app.example/mcp" }));

    Ok(())
}

// The metadata names the scopes a client may ask for at once: the areas ticked for a new token and writing, not
// `admin`, which a person ticks on purpose. A client gets it by asking for it.
#[laravel::test(app = authorized)]
async fn the_endpoint_publishes_who_issues_its_tokens(app: Application) -> laravel::Result<()> {
    let response = app.get("/.well-known/oauth-protected-resource/mcp").await;

    response
        .assert_ok()
        .assert_header("cache-control", "public, max-age=3600")
        .assert_header("vary", "X-Forwarded-Host")
        .assert_json(json!({
            "resource": laravel::url::to("/mcp"),
            "authorization_servers": [ISSUER],
            "scopes_supported": ["notes", "mcp:write"],
            "bearer_methods_supported": ["header"],
        }));
    assert_eq!(resource(&laravel::url::to("/")), laravel::url::to("/mcp"));

    Ok(())
}

// The challenge names what a client asks for to begin with (MCP authorization, scope selection): reading the areas
// ticked for a new token. Writing it asks for when a tool needs it.
#[laravel::test(app = authorized)]
async fn a_client_without_a_working_token_is_told_where_to_get_one(app: Application) -> laravel::Result<()> {
    let pointer = format!(
        r#"resource_metadata="{}", scope="notes""#,
        laravel::url::to("/.well-known/oauth-protected-resource/mcp")
    );

    list_tools(&app, None)
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", &format!("Bearer {pointer}"));
    list_tools(&app, Some("cm_1_guessed"))
        .await
        .assert_unauthorized()
        .assert_header(
            "www-authenticate",
            &format!(r#"Bearer error="invalid_token", {pointer}"#),
        );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_an_authorization_server_nothing_points_to_one(app: Application) -> laravel::Result<()> {
    app.get("/.well-known/oauth-protected-resource/mcp")
        .await
        .assert_not_found();
    list_tools(&app, None)
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Bearer");

    Ok(())
}

#[laravel::test(app = authorized)]
async fn a_token_bound_to_the_endpoint_works_there_and_one_bound_elsewhere_doesnt(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let here = ada
        .create_token("Agent")
        .abilities([Area::Notes.ability(), WRITE])
        .for_resource(resource(&laravel::url::to("/")))
        .expires_in_minutes(60)
        .await?;
    let elsewhere = ada
        .create_token("Agent")
        .abilities([Area::Notes.ability()])
        .for_resource("https://other.example.com/mcp")
        .await?;

    let listed = list_tools(&app, Some(here.plain_text_token.expose())).await;
    listed.assert_ok();
    let tools = listed.json();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"notes_add"), "{names:?}");
    assert!(!names.contains(&"admin_users_count"), "{names:?}");

    list_tools(&app, Some(elsewhere.plain_text_token.expose()))
        .await
        .assert_unauthorized()
        .assert_header_contains("www-authenticate", r#"error="invalid_token""#);

    Ok(())
}

async fn call_tool(app: &Application, token: &str, tool: &str) -> TestResponse {
    let arguments = if tool == "notes_add" {
        json!({ "body": "Milk" })
    } else {
        json!({})
    };
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": tool, "arguments": arguments },
        }))
        .await
}

fn names(listed: &TestResponse) -> Vec<String> {
    listed.json()["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

/// A token an authorization server issued for the endpoint, to read `areas` and whatever else `abilities` adds.
async fn bound_token(user: &User, abilities: &[Ability]) -> laravel::Result<String> {
    let token = user
        .create_token("Agent")
        .abilities(abilities.iter().copied())
        .for_resource(resource(&laravel::url::to("/")))
        .expires_in_minutes(60)
        .await?;

    Ok(token.plain_text_token.expose().to_owned())
}

// A client that signed in to read is offered the tools that write; calling one asks it to sign in again with writing
// (MCP authorization, step-up, RFC 6750 §3.1), and the tool doesn't run.
#[laravel::test(app = authorized)]
async fn a_client_that_may_only_read_is_asked_to_allow_writing_when_a_tool_writes(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = bound_token(&ada, &[Area::Notes.ability()]).await?;

    assert_eq!(
        names(&list_tools(&app, Some(&token)).await),
        ["notes_list", "notes_add"]
    );
    let response = call_tool(&app, &token, "notes_add").await;

    response
        .assert_forbidden()
        .assert_header(
            "www-authenticate",
            &format!(
                r#"Bearer error="insufficient_scope", scope="notes mcp:write", resource_metadata="{}", error_description="This tool changes data, and the token may only read: sign in again and allow mcp:write.""#,
                laravel::url::to("/.well-known/oauth-protected-resource/mcp")
            ),
        )
        .assert_exact_json(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "error": {
                "code": -32000,
                "message": "[mcp-access.needs_write] This tool changes data, and the token may only read: sign in again and allow mcp:write.",
            },
        }));
    assert_eq!(Note::query().count().await?, 0);
    assert_eq!(McpAction::query().count().await?, 0);
    call_tool(&app, &token, "notes_list")
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "structuredContent": { "notes": [] } } }));

    let writing = bound_token(&ada, &[Area::Notes.ability(), WRITE]).await?;
    call_tool(&app, &writing, "notes_add")
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "isError": false } }));
    assert_eq!(Note::query().count().await?, 1);

    Ok(())
}

/// The answer to a tool a token may not use, as if it weren't there.
fn unknown(tool: &str) -> Value {
    json!({ "id": 7, "error": { "code": -32602, "message": format!("Unknown tool: {tool}") } })
}

// Signing in again only helps where writing could be given: not to a holder who may not give it, not in an area that
// is only open for reading, and not to a token from the pages, whose client can't sign in.
#[laravel::test(app = authorized)]
async fn writing_is_only_offered_where_signing_in_again_could_give_it(app: Application) -> laravel::Result<()> {
    let reader = User::named("Reader").await?;
    let token = bound_token(&reader, &[Area::Notes.ability()]).await?;
    assert_eq!(names(&list_tools(&app, Some(&token)).await), ["notes_list"]);
    call_tool(&app, &token, "notes_add")
        .await
        .assert_ok()
        .assert_json(unknown("notes_add"));

    let ada = User::named("Ada").await?;
    let token = bound_token(&ada, &[Area::Notes.ability()]).await?;
    McpSettings::current()
        .await?
        .with_state(Area::Notes, AreaState::ReadOnly)
        .save()
        .await?;
    assert_eq!(names(&list_tools(&app, Some(&token)).await), ["notes_list"]);
    McpSettings::current()
        .await?
        .with_state(Area::Notes, AreaState::On)
        .save()
        .await?;

    let from_the_pages = ada.token(&[Area::Notes], Access::Read).await?;
    assert_eq!(names(&list_tools(&app, Some(&from_the_pages)).await), ["notes_list"]);
    call_tool(&app, &from_the_pages, "notes_add")
        .await
        .assert_ok()
        .assert_json(unknown("notes_add"));
    assert_eq!(Note::query().count().await?, 0);

    Ok(())
}

// Without an authorization server there's no one to sign in again with, whatever the token is bound to.
#[laravel::test(app = common::create)]
async fn without_an_authorization_server_a_token_that_reads_keeps_reading(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = bound_token(&ada, &[Area::Notes.ability()]).await?;

    assert_eq!(names(&list_tools(&app, Some(&token)).await), ["notes_list"]);
    call_tool(&app, &token, "notes_add")
        .await
        .assert_ok()
        .assert_json(unknown("notes_add"));

    Ok(())
}

// Whether writing could be given costs the application a query: only listing and calling tools ask it.
#[laravel::test(app = authorized)]
async fn only_the_tools_ask_whether_writing_could_be_given(app: Application) -> laravel::Result<()> {
    let unasked = User::named("Unasked").await?;
    let token = bound_token(&unasked, &[Area::Notes.ability()]).await?;

    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_ok();
    list_tools(&app, Some(&token)).await.assert_server_error();

    Ok(())
}
