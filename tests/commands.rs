//! The console commands, which look after MCP without any page.

mod common;

use common::{Area, User};
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::ApiToken;
use laravel_rust_mcp_access::{Access, AreaState, McpSettings, access_of, reaches};

#[laravel::test(app = common::create)]
async fn a_token_from_the_api_tokens_command_reaches_its_areas(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.command(&format!(
        "api-tokens:issue {} Laptop --ability notes --ability mcp:write",
        ada.id
    ))
    .await
    .assert_successful()
    .assert_output_contains("cm_");

    let token = ApiToken::query().first_or_fail().await?;
    assert!(reaches(&ada, &token, Area::Notes).await?);
    assert_eq!(access_of(&token), Access::ReadWrite);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn mcp_is_switched_off(app: Application) -> laravel::Result<()> {
    app.command("mcp-access:disable").await.assert_successful();

    assert!(!app.scope(McpSettings::current).await?.is_enabled());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn mcp_is_switched_on_again_with_its_areas_as_they_were(app: Application) -> laravel::Result<()> {
    McpSettings::current()
        .await?
        .with_state(Area::Notes, AreaState::ReadOnly)
        .save()
        .await?;

    app.command("mcp-access:disable").await.assert_successful();
    app.command("mcp-access:enable").await.assert_successful();

    let settings = app.scope(McpSettings::current).await?;
    assert!(settings.is_enabled());
    assert_eq!(settings.state(Area::Notes), AreaState::ReadOnly);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_log_lists_the_latest_calls(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    app.post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2025-11-25")
        .json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "notes_add", "arguments": { "body": "Milk" } },
        }))
        .await
        .assert_ok();

    app.command("mcp-access:log")
        .await
        .assert_successful()
        .assert_output_contains("notes_add")
        .assert_output_contains("done");

    Ok(())
}
