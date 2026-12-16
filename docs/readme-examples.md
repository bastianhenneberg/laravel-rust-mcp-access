# The README's examples, compiled

The README shows each example as you would write it. Here each one, under the README's section it stands in, has what it
needs around it to compile, in lines starting with `#` that rustdoc hides: `cargo test --doc --all-features` compiles
them, and `tests/readme.rs` checks that both READMEs show the same code as these, the German one with its comments
translated.

## Example 1 – the introduction

```rust,no_run
use laravel_rust_api_tokens::{Abilities, ApiTokensServiceProvider};
use laravel_rust_mcp_access::McpAccessServiceProvider;

# fn example() { laravel::Application::configure().with_providers(|providers| {
providers.add(ApiTokensServiceProvider::new::<User>().abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>())));
providers.add(McpAccessServiceProvider::<User>::new(tools()));
# }).with_routing(|routing, _| {
routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
# }); }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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

## Example 2 – Register the provider

```rust,no_run
# use laravel::Application;
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider};
use laravel_rust_mcp_access::{McpAccessServiceProvider, McpArea};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Notes,
    Admin,
}

impl McpArea for Area {
    const ALL: &'static [Self] = &[Area::Notes, Area::Admin];

    fn ability(self) -> Ability {
        // Ticked for a new token unless it is opt-in, as the administration is...
        const NOTES: Ability = Ability::new("notes", "Notes").preselected();
        const ADMIN: Ability = Ability::new("admin", "Administration");

        match self {
            Area::Notes => NOTES,
            Area::Admin => ADMIN,
        }
    }
}

# fn example() {
Application::configure()
    .with_providers(|providers| {
        providers.add(
            ApiTokensServiceProvider::new::<User>()
                .prefix("cm")
                .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>())),
        );
        providers.add(McpAccessServiceProvider::<User>::new(tools()));
    })
# ; }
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

## Example 3 – Connect users

```rust,no_run
use laravel_rust_api_tokens::{Ability, HasApiTokens};
use laravel_rust_mcp_access::{McpHolder, Reach, WRITE};

impl HasApiTokens for User {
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
    // find_token_holder, token_holder_id, may_use_tokens... as for any API token, and whether the user may give a
    // token an ability: changing things unless a guest, an area where they reach it.
    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        if ability.name() == WRITE.name() {
            return Ok(!self.is_guest);
        }

        laravel_rust_mcp_access::may_grant(self, ability).await
    }
}

impl McpHolder for User {
    type Area = Area;

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    // Checked on every request: whatever keeps the user out of the browser keeps their tokens out too.
    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    // Every area by name, so that one added later stays closed until you decide who reaches it.
    fn may_reach(&self, area: Area, _reach: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(match area {
            Area::Notes => true,
            Area::Admin => self.is_admin,
        }))
    }
}
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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
# fn main() {}
```

## Example 4 – Connect users

```rust,no_run
# use laravel_rust_mcp_access::Reach;
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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
fn may_reach(&self, area: Area, reach: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
    let since_admin = match reach {
        Reach::Granting => true,
        Reach::Through(token) => self.admin_since.is_some_and(|since| token.created_at >= since),
    };
    std::future::ready(Ok(match area {
        Area::Notes => true,
        Area::Admin => self.is_admin && since_admin,
    }))
}
# }
# fn main() {}
```

## Example 5 – What only your application knows

```rust,no_run
# fn example() { laravel::Application::configure()
.with_routing(|routing, _| {
    routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
    routing.web(|route| {
        route.prefix("/admin").group(laravel_rust_mcp_access::admin_routes);
        route.prefix("/super-admin").group(laravel_rust_mcp_access::settings_routes);
    });
})
# ; }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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

## Example 6 – What only your application knows

```rust,no_run
# use laravel_rust_mcp_access::{McpAccessServiceProvider, OwnTokens};
# fn example() { let _ =
McpAccessServiceProvider::<User>::new(tools()).administered_by(OwnTokens::<User>::new())
# ; }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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

## Example 7 – Switch it on

```rust,no_run
# async fn example() -> laravel::Result<()> {
laravel::feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
# Ok(()) }
# fn main() {}
```

## Example 8 – Pages

```rust,no_run
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_mcp_access::assert_ui_current("resources/js");
}
# fn main() {}
```

## Example 9 – Signing in through OAuth

```rust,no_run
# use laravel_rust_mcp_access::McpAccessServiceProvider;
# fn example() { laravel::Application::configure().with_providers(|providers| {
providers.add(McpAccessServiceProvider::<User>::new(tools()).authorized_by("https://example.com"));
# }).with_routing(|routing, _| {
routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
# }); }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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

## Example 10 – Tools

```rust,no_run
# use serde_json::Value;
#[laravel::input]
#[derive(schemars::JsonSchema)]
struct NewNote {
    #[validate(required, max_length(200))]
    body: String,
}

# struct AddNote;
# impl AddNote {
fn input_schema(&self) -> serde_json::Map<String, Value> {
    laravel_rust_mcp_access::schema::<NewNote>()
}
# }
# fn main() {}
```

## Example 11 – Looking after tokens

```rust,no_run
# use std::collections::HashMap;
# use laravel::prelude::*;
# use laravel_rust_api_tokens::USER;
# use laravel_rust_mcp_access::{Asking, Described, Holder, HolderIds, McpAdministration, Visible};
# struct Administration;
# const MANAGE_MCP: &str = "manage-mcp";
# impl User { async fn has_permission(&self, _: &&str) -> laravel::Result<bool> { Ok(true) } }
impl McpAdministration for Administration {
    type Admin = User;

    // Who opens the token pages, and who switches MCP for the installation: no default, so neither is open by mistake.
    async fn may_oversee(&self, admin: &User) -> laravel::Result<bool> {
        admin.has_permission(&MANAGE_MCP).await
    }

    async fn may_switch(&self, admin: &User) -> laravel::Result<bool> {
        Ok(admin.is_super_admin)
    }

    async fn visible(&self, admin: &User) -> laravel::Result<Visible> {
        // Everyone's but the super admins', within the list's own query...
        let hidden = User::query().filter(User::is_super_admin.eq(true)).select_column(User::id);
        Ok(Visible::Except(vec![HolderIds::new(USER, hidden)]))
    }

    async fn describe(
        &self,
        admin: &User,
        holders: Vec<Holder>,
        asking: Asking,
    ) -> laravel::Result<HashMap<Holder, Described>> {
        // The holders still there that `admin` may see: their name, where to see them, and whether
        // `admin` may revoke their tokens...
#         Ok(HashMap::new())
    }
}
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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

## Example 12 – Without Inertia

```rust,no_run
use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::{View, data, view};
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_mcp_access::{Access, NewToken, issue};

pub async fn index(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let tokens = me.tokens().await?;

    Ok(view("tokens.index", data! { tokens }))
}

pub async fn store(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let new = NewToken { name: "Laptop".into(), access: Access::Read, areas: vec![Area::Notes], expires_in_days: None };
    // The secret is in `plain_text_token` this once and never again.
    let issued = issue(&me, new).await?;

    Ok(view("tokens.created", data! { plain => issued.plain_text_token.expose() }))
}
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area {
#     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
#     fn ability(self) -> laravel_rust_api_tokens::Ability {
#         laravel_rust_api_tokens::Ability::new("notes", "Notes")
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

## Example 13 – TypeScript

```rust,no_run
use laravel_rust_mcp_access::{ListedToken, OfferedArea};
use laravel_rust_wayfinder::Page;

#[derive(Page)]
#[page("profile/Edit")]
struct Edit {
    tokens: Vec<ListedToken>,
    areas: Vec<OfferedArea>,
}
# fn main() {}
```
