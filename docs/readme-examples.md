# The README's examples, compiled

The README shows its example as you would write it. Here it has what it needs around it to compile, in lines starting
with `#` that rustdoc hides: `cargo test --doc --all-features` compiles it, and `tests/readme.rs` checks that both
READMEs show the same code, the German one with its comments translated. The guide's examples, in `docs/guide.md`,
are compiled as part of the crate's documentation.

## Example 1 – Quick start

```rust,no_run
use laravel_rust_api_tokens::{Abilities, ApiTokensServiceProvider};
use laravel_rust_mcp_access::McpAccessServiceProvider;

# mod routes {
#     pub mod api {
#         pub fn routes(_route: &mut laravel::routing::Router) {}
#     }
# }
# fn example() { laravel::Application::configure().with_providers(|providers| {
providers.add(
    ApiTokensServiceProvider::new::<User>()
        .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>())),
);
providers.add(McpAccessServiceProvider::<User>::new(tools()));
# }).with_routing(|routing, _| {

// MCP clients look for the endpoint's metadata at the root, so the api group gets no prefix of its own,
// and every other API route names `/api` itself, as below.
routing
    .api(|route| {
        laravel_rust_mcp_access::routes::<User>(route);
        route.prefix("/api").group(routes::api::routes);
    })
    .api_prefix("");
# }); }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", laravel_rust_api_tokens::text!("Notes"))
#     }
# }
# #[laravel::model::model]
# #[derive(laravel::auth::Authenticatable)]
# struct User {
#     id: i64,
#     #[auth(username)]
#     name: String,
#     #[serde(skip)]
#     password: laravel::hash::PasswordHash,
#     #[serde(skip)]
#     remember_token: Option<laravel::auth::RememberToken>,
#     is_active: bool,
#     is_admin: bool,
#     is_guest: bool,
#     is_super_admin: bool,
#     admin_since: Option<laravel::time::Timestamp>,
# }
# impl laravel_rust_api_tokens::HasApiTokens for User {
#     type Key = i64;
#     async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> {
#         Ok(None)
#     }
#     fn token_holder_id(&self) -> i64 {
#         self.id
#     }
#     async fn may_use_tokens(&self) -> laravel::Result<bool> {
#         Ok(true)
#     }
#     async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> {
#         Ok(true)
#     }
# }
# impl laravel_rust_mcp_access::McpHolder for User {
#     type Area = Area;
#     fn holder_name(&self) -> String {
#         self.name.clone()
#     }
#     async fn may_use_mcp(&self) -> laravel::Result<bool> {
#         Ok(true)
#     }
#     async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> {
#         Ok(true)
#     }
# }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```
