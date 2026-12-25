//! A tool that panics at `/mcp`, where no task of the entrance's catches it: the tool's error, and a call that writes in
//! the log as failed.

#[expect(
    dead_code,
    reason = "this binary builds an application with tools of its own and needs few of the shared helpers"
)]
mod common;

use std::sync::Arc;

use common::{AddThenPanic, Area, ListNotes, Note, Panics, User};
use laravel::testing::prelude::*;
use laravel_rust_mcp_access::{Access, McpAction, Origin, Outcome, Tool, ToolPanicked};

fn panicking() -> Vec<Arc<dyn Tool<User>>> {
    vec![Arc::new(ListNotes), Arc::new(Panics), Arc::new(AddThenPanic)]
}

fn with_panicking_tools() -> Application {
    common::configure_with_tools(|provider| provider, common::api_tokens(), panicking)
        .refresh_database()
        .create()
}

#[laravel::test(app = with_panicking_tools)]
async fn a_tool_that_panics_at_mcp_is_the_tools_error_and_a_write_is_logged(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.token(&[Area::Notes], Access::ReadWrite).await?;
    let call = |tool: &'static str| {
        app.post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2025-06-18")
            .json(json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": tool, "arguments": { "body": "Milk" } },
            }))
    };

    for tool in ["notes_panic", "notes_add_then_panic"] {
        call(tool)
            .await
            .assert_ok()
            .assert_reported::<ToolPanicked>()
            .assert_json(json!({
                "id": 5,
                "result": {
                    "isError": true,
                    "content": [{ "type": "text", "text": "[mcp-access.failed] Something went wrong." }],
                },
            }));
    }
    assert_eq!(Note::query().count().await?, 0);
    let logged = McpAction::query().get().await?;
    assert_eq!(logged.len(), 1, "only the call that writes is logged");
    assert_eq!(logged[0].outcome, Outcome::Failed);
    assert!(matches!(logged[0].origin(), Origin::Token { .. }));
    call("notes_list").await.assert_ok();

    Ok(())
}
