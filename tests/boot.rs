// What the application declares is checked when it boots: an area declared twice stops it with the area's name.
#[expect(dead_code, reason = "the shared test application; this binary takes only part of it")]
mod common;

use std::sync::Arc;

use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{Ability, HasApiTokens, text};
use laravel_rust_mcp_access::{Caller, McpAccessServiceProvider, McpArea, McpEntrance, McpHolder, Reach, Tool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Twice {
    Notes,
    MoreNotes,
}

impl McpArea for Twice {
    const ALL: &'static [Self] = &[Twice::Notes, Twice::MoreNotes];

    fn ability(self) -> Ability {
        Ability::new("notes", text!("Notes"))
    }
}

/// A holder no token ever finds: the boot stops before anyone signs in.
struct Nobody;

impl HasApiTokens for Nobody {
    type Key = i64;

    fn find_token_holder(_: &str, _: i64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send {
        std::future::ready(Ok(None))
    }

    fn token_holder_id(&self) -> i64 {
        0
    }

    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(false))
    }

    fn may_grant(&self, _: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(false))
    }
}

impl McpHolder for Nobody {
    type Area = Twice;

    fn holder_name(&self) -> String {
        String::new()
    }

    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(false))
    }

    fn may_reach(&self, _: Twice, _: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(false))
    }
}

#[laravel::test]
async fn an_area_declared_twice_stops_the_boot_with_its_name() -> laravel::Result<()> {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(McpAccessServiceProvider::<Nobody>::new(
                Vec::<Arc<dyn Tool<Nobody>>>::new(),
            ));
        })
        .create();

    let failed = app.boot().await.unwrap_err();

    assert!(
        format!("{failed:#}").contains("The MCP area `notes` is declared twice."),
        "{failed:#}"
    );

    Ok(())
}

/// An entrance of the tests' holders whose one tool is listed twice.
struct Doubled;

impl McpEntrance for Doubled {
    type Holder = common::User;

    const NAME: &'static str = "doubled";

    fn tools() -> Vec<Arc<dyn Tool<common::User>>> {
        vec![Arc::new(common::ListNotes), Arc::new(common::ListNotes)]
    }

    fn caller(_: &Request) -> impl Future<Output = laravel::Result<Option<Caller<common::User>>>> + Send {
        std::future::ready(Ok(None))
    }
}

#[laravel::test]
async fn an_entrance_opened_twice_or_with_a_tool_twice_stops_the_boot_with_its_name() -> laravel::Result<()> {
    for (provider, error) in [
        (
            (|provider| provider.entrance::<common::Agents>())
                as fn(McpAccessServiceProvider<common::User>) -> McpAccessServiceProvider<common::User>,
            "The MCP entrance `agents` is opened twice.",
        ),
        (
            |provider| provider.entrance::<Doubled>(),
            "The MCP tool `notes_list` is declared twice for the entrance `doubled`.",
        ),
    ] {
        let failed = common::configure_with(provider).create().boot().await.unwrap_err();

        assert!(format!("{failed:#}").contains(error), "{failed:#}");
    }

    Ok(())
}
