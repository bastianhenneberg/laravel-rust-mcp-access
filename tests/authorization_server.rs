mod common;

use common::{Area, User};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_mcp_access::{McpArea, WRITE, resource};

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

// A client asks for the scopes the endpoint names to begin with (MCP authorization, scope selection): the areas ticked
// for a new token and writing, not `admin`, which a person ticks on purpose. A client gets it by asking for it.
#[laravel::test(app = authorized)]
async fn the_endpoint_publishes_who_issues_its_tokens(app: Application) -> laravel::Result<()> {
    let response = app.get("/.well-known/oauth-protected-resource/mcp").await;

    response
        .assert_ok()
        .assert_header("cache-control", "public, max-age=3600")
        .assert_json(json!({
            "resource": laravel::url::to("/mcp"),
            "authorization_servers": [ISSUER],
            "scopes_supported": ["notes", "mcp:write"],
            "bearer_methods_supported": ["header"],
        }));
    assert_eq!(resource(), laravel::url::to("/mcp"));

    Ok(())
}

#[laravel::test(app = authorized)]
async fn a_client_without_a_working_token_is_told_where_to_get_one(app: Application) -> laravel::Result<()> {
    let pointer = format!(
        r#"resource_metadata="{}", scope="notes mcp:write""#,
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
        .for_resource(resource())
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
