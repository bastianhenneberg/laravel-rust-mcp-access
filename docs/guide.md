# Requirements

- Rust 1.99 or newer
- `laravel-rust` 0.7 with a database driver, and the `features` table (`laravel::feature::table!()`), where the switches
  are kept
- `laravel-rust-api-tokens` 0.11, set up as [its guide](https://docs.rs/laravel-rust-api-tokens) says, for the same
  holder type
- With `ui`: `laravel-rust-wayfinder` 0.6 in the application, with its `WayfinderServiceProvider`, for the
  pages' types
- `schemars` 1, to derive the schema of your tools' arguments
- A `users` table, or whatever holds your tokens. PostgreSQL, MySQL 8.4, MariaDB 11.8 and SQLite are tested.

| Feature | Default | What it does |
| --- | --- | --- |
| `ui` | no | The pages for tokens, the log and the settings, rendered with Inertia, their props typed in Rust for `wayfinder:generate`, and `laravel mcp-access:ui`. Without it the same routes answer JSON. Brings `typescript`. |
| `typescript` | no | `ts_rs::TS` for the types pages show, such as `ListedToken`, so a page of yours that passes them on is typed too (see [TypeScript](#typescript)). |

# 1. Install

```sh
cargo add laravel-rust-mcp-access                # the endpoint, tokens, log and JSON routes
cargo add laravel-rust-mcp-access --features ui  # with the pages
```

With `ui`, `laravel mcp-access:ui` writes the pages into `resources/js` once the provider is registered (see
[Migrate](#4-migrate) and [Pages](#pages)).

The pages are built from your application's [shadcn/ui](https://ui.shadcn.com) components `badge`, `button`, `checkbox`,
`dialog`, `field`, `input`, `label`, `radio-group` and `switch`. While one is missing, the command writes nothing and
names the ones to add:

```sh
npx shadcn@latest add badge button checkbox dialog field input label radio-group switch
```

# 2. Register the provider

Declare the areas a token may be limited to as an enum, in the order your pages show them. Each area is an API token
ability, so a misspelled name stops the build:

```rust,no_run
# use laravel::Application;
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider, text};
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
        const NOTES: Ability = Ability::new("notes", text!("Notes")).preselected();
        const ADMIN: Ability = Ability::new("admin", text!("Administration"));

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
                .prefix("app")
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

`abilities::<Area>()` hands the API tokens every area and `WRITE` (`mcp:write`), which lets a token change things; add
your application's own abilities next to them. A label is English text, `text!("…")`, which is also the key of its
translation. `secret_fields(["iban"])` keeps more fields out of the log. How many tokens a holder may have, how long
they work and how many guesses an address may make are the API tokens' settings. The application doesn't boot with two
areas or two tools of one name.

# 3. Connect users

Implement `HasApiTokens` for whoever holds tokens, usually your user model, as [the API tokens'
guide](https://docs.rs/laravel-rust-api-tokens) shows, and `McpHolder` on top:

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

        // Answer your application's own abilities before this: it grants every ability that isn't an area.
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
# fn main() {}
```

A token reaches an area while it has the area's ability and its holder may still reach the area and grant the ability,
both asked on every request, so taking a permission away takes it from the user's tokens at once. `may_reach` has no
default: an application whose `may_grant` says yes, and that forgot `may_reach`, would open every area to everyone.
Likewise `mcp:write`: a holder whose `may_grant` refuses it issues only tokens that read, and their tokens stop writing.
`laravel_rust_mcp_access::may_grant` answers the areas by `may_reach`, so whatever offers abilities from `grantable`,
such as the consent page of an authorization server, offers only the areas the holder reaches.

`Reach` tells `may_reach` how it is asked: `Reach::Granting` to give the area, on the token form, a consent page and the
pages that list the areas, `Reach::Through(token)` for a request that came with that token, and `Reach::Agent(agent)`
for a call through one of the application's [entrances](#entrances-for-callers-you-check-yourself). An application that
holds some tokens to less than their holder answers by the token, such as a token made before its holder became an
administrator, which keeps out of the administration:

```rust,no_run
# use laravel_rust_mcp_access::Reach;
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
fn may_reach(&self, area: Area, reach: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
    let since_admin = match reach {
        Reach::Granting => true,
        Reach::Through(token) => self.admin_since.is_some_and(|since| token.created_at >= since),
        Reach::Agent(_) => false,
    };
    std::future::ready(Ok(match area {
        Area::Notes => true,
        Area::Admin => self.is_admin && since_admin,
    }))
}
# }
# fn main() {}
```

Every API token of the application counts, whatever it was issued for: one with an area's ability, or with `*`, reaches
the area as far as its holder may, and one without any reaches nothing. An ability is known by its name alone, so an
application ability given later under the name of an area you dropped comes back to life in the tokens that still carry
it.

`speaking`, `translate` and `translate_errors` are optional: they run a request in the user's language and translate
what the package tells a client (`Notice`, with keys such as `mcp-access.not_found`, among them
`mcp-access.needs_write`, the request to sign in again with writing) and validation messages. `Notice::ALL` lists one of
each, for a test of yours that every one is translated. `mcp-access.try_again_in`, the time to wait, is a plural
message: translate a notice with a `count()` by it, such as `trans_choice(notice.key(), count, ())` with
`laravel-rust-localization` 0.8, which fills in `:count`
(`{"one": "… in :count second.", "other": "… in :count seconds."}`).

Log entries keep the holder's kind and key rather than a foreign key, so the log stays readable after an account is
gone. Revoke an account's tokens with it, as [the API tokens' guide](https://docs.rs/laravel-rust-api-tokens) says.

Users needn't be the only holders. Another kind, such as a service account that works only through tokens, implements
both traits too, with its own `holder_kind`. An enum over both kinds, implementing them by asking whichever it is, is
then what the endpoint and the tools work with (`routes::<Actor>`, `Tool<Actor>`).

# 4. Migrate

```sh
laravel mcp-access:ui        # with `ui`: the pages, now that the provider is registered
laravel wayfinder:generate   # with `ui`: their props' types
laravel migrate
```

This creates `mcp_actions` and `mcp_token_clients`, which keeps the client that last used a token; the tokens are in the
API tokens' `api_tokens`. Coming from 0.1, read
[UPGRADING.md](https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/UPGRADING.md#from-01-to-02) first.

The switches are kept in the framework's `features` table, which a new application doesn't have. If yours has none yet,
add its migration before migrating:

```rust,no_run
// database/migrations/2026_01_01_000000_create_features_table.rs
laravel::feature::table!();
# fn main() {}
```

# 5. What only your application knows

Your tools, who may look after MCP, and whose tokens they see. Mount the endpoint among the API routes, which keep no
session and check no CSRF token, and the token pages and the settings under the prefixes of your choice. They bring
their guard with them: `Authenticate`, and `404` for whoever your `McpAdministration` turns away:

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

Who may open the token pages (`may_oversee`) and the settings (`may_switch`), whose tokens and log entries each person
there sees, and whose tokens they may revoke, your application answers through `McpAdministration` (see [Looking after
tokens](#looking-after-tokens)). An application whose only holders are its users and where everyone looks after just
their own tokens hands in `OwnTokens`:

```rust,no_run
# use laravel_rust_mcp_access::{McpAccessServiceProvider, OwnTokens};
# fn example() { let _ =
McpAccessServiceProvider::<User>::new(tools()).administered_by(OwnTokens::<User>::new())
# ; }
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

Without either, the token pages and the settings answer `404` to everyone.

# 6. Switch it on

The endpoint answers while the feature flag `mcp-access` is on, and it is from the start. Switched off, MCP is gone: the
endpoint and the token pages answer `404`, as a path that doesn't exist, `menu()` lists only the settings, which stay to
switch it on again, and the log records nothing. What is stored stays: tokens, log and areas are all there again once it
is back on:

```rust,no_run
# async fn example() -> laravel::Result<()> {
laravel::feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
# Ok(()) }
# fn main() {}
```

`laravel mcp-access:disable` and `laravel mcp-access:enable` do the same, and so does the settings page, the one page of
the package that stays while MCP is off, so that it can switch MCP on again. A token is revoked while MCP is off on the
API tokens' page.

Apart from the switch, the settings keep each area on, to reading only, or off (`McpSettings`, stored under
`mcp-access_areas`). Switching MCP off and on again leaves them as they were. The settings page shows the areas the
application declares; saving it keeps the state stored for an area it doesn't declare, such as one of a module a build
of the application leaves out, so a later build with that area finds it as it was left. A state this version can't read,
such as one a newer version or a hand wrote, switches its area off, and states stored as anything but a map, switched
off as a flag, not stored as JSON or deleted switch every area off, with a warning in the log, until the settings are
saved. Saving them then keeps only the areas the page shows: the states of areas the build doesn't declare can't be read
either, so a later build finds those areas on, as 0.6.0 did. States not stored as JSON or deleted are replaced by
`"unreadable"` on the first read, which keeps every area off; the others stay as they are. Only where no states were
ever stored is every area on. `mcp-access_areas_stored` notes that some were, set by the first read through
`McpSettings` (the settings page, issuing a token, any MCP request), also for states an earlier version stored. Until
then, states that break or are deleted count as never stored and open every area: an application that reads only
`feature::all()`, as for its shared features, stores the states without the note. `mcp-access_changing` says nothing:
every change of the switches writes it first, so that two at the same moment run one after the other.

`laravel feature:purge` without names deletes the stored value of every flag, these too, and with them the note that
states were stored. MCP and every area are then on again, whatever was switched off, and no event tells it. To clean up
in a deployment, run `laravel feature:purge --except-defined`, which deletes only the flags the application no longer
defines.

`laravel_rust_mcp_access::menu().await?` lists the package's pages you mounted, for your menu, with their label key,
link and flag, and only the settings while MCP is off. Show the token pages to whom `may_oversee` lets in, and the
settings to whom `may_switch` does.

# Pages

With the `ui` feature the pages come with the crate. Run `laravel mcp-access:ui` after installing and after every
update: it writes them to `resources/js/pages/vendor/mcp-access` and `resources/js/vendor/mcp-access`, replacing what an
earlier version wrote, and Vite builds them with your own pages. Check the files in.

The command replaces and removes only files that start with its line `// Generated by laravel-rust-mcp-access …`. A file
of your own where a page goes, or a symbolic link on the way, stops it before it writes anything, with a message naming
the path; a file of your own in those folders stays where it is.

So that no update goes unnoticed, add a test:

```rust,no_run
# #[cfg(feature = "ui")]
# mod example {
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_mcp_access::assert_ui_current("resources/js");
}
# }
# fn main() {}
```

Until the copy matches the crate, it fails with a message that names the files and ends in ``Run `laravel
mcp-access:ui`.``

The pages read their props from `@/wayfinder/pages`, which `laravel wayfinder:generate` writes from the package's Rust
types; their names begin with `Mcp`. Run it after `laravel mcp-access:ui`, and after every update.

The pages import shadcn/ui's components from `@/components/ui`, where shadcn puts them in every application, and bring
their own page header, form sections and dialogs. Their lists are drawn by your application's table, so they look like
all of your lists: render the package's pages and components inside `McpAccessUi` and hand it your table.

```tsx
import { McpAccessUi } from '@/vendor/mcp-access/ui';

<McpAccessUi DataTable={DataTable}>{page}</McpAccessUi>
```

`DataTable` takes `McpTableProps` from the same file: columns, rows, a label, the text for no rows, and with `query` and
`pages` the server sorts, filters and pages the list. Its `filters` come as data, `McpTableFilter`, a choice among
options or a day, so your table draws them with its own filter controls. The pages also need `react` 19 and
`@inertiajs/react` 3.

Where your `McpAdministration` asks for a confirmation before MCP or an area opens (`confirm_opening`), the settings page
shows the reason you refuse with, the first of the validation errors, at the switch. Hand `McpAccessUi` a component
`Confirmation` that lets one confirm, and the page shows it above the switches:
`<McpAccessUi DataTable={DataTable} Confirmation={Confirmation}>`. It takes no props, so give what it needs to the page
as a shared prop.

After a change the package flashes a toast, `flash.toast`, whose `message` is a key of its wording, such as
`mcp-access.tokens.revoked`. A toast shows on whichever page the change leads to, so the wording of the toasts alone is
in `@/vendor/mcp-access/toasts` (`toasts`, by language), small enough to load with every page; the rest of the wording
comes with the pages. Look a toast's key up there when your translations have none.

Besides the pages for the tokens, the log and the settings, `vendor/mcp-access/components/McpTokens` has
`McpTokensSection`, a user's own tokens with a dialog for a new one and the new token shown once, and `McpTokenList` for
an administrator's list. `vendor/mcp-access/components/McpActions` has `McpActionLog`, the log of what tokens did, and
`McpActionsSection`, a user's own last entries. The package brings its wording in German and English
(`vendor/mcp-access/i18n`); any text can be overridden under the same key in the translations your pages share.

# The endpoint

`POST /mcp` speaks Streamable HTTP without sessions and always answers with JSON. It offers `tools/list` and
`tools/call` in protocol version 2026-07-28 and, for older clients, in 2025-11-25 and 2025-06-18. Each request is
checked by the rules of its version:

- 2026-07-28 (`server/discover`): each request names its version and the client's capabilities in `_meta`, and its
  headers `MCP-Protocol-Version`, `Mcp-Method` and, for `tools/call`, `Mcp-Name` (plain or as `=?base64?…?=`) say what
  the body says, each sent once. Otherwise it gets `400`: `-32020` for a header, `-32602` for `_meta`. Every result
  names the server in `_meta` as your application's `APP_NAME`, and `tools/list` may be kept only by this token's client
  and not past the moment (`ttlMs: 0`, `cacheScope: "private"`), because the areas and switches decide what is in it.
- 2025-11-25 and 2025-06-18 begin with `initialize`; every request after it names its version in `MCP-Protocol-Version`.
  One that leaves the header out is answered in 2025-06-18, the oldest version the server speaks: the specification has
  a server assume 2025-03-26 then, which this one doesn't speak, and it keeps no session to know the one agreed on.
- A version the server doesn't speak gets `400` with `-32022`, the versions it speaks and the one requested. A body that
  isn't JSON gets `400` with `-32700`.

- The token is checked by the API tokens, with their limits: at most 30 failed tokens a minute per address and 100
  looked up at once, a token in the URL or more than one `Authorization` header refused. A missing token gets `401` with
  `WWW-Authenticate: Bearer`; a wrong or expired one, or one whose holder may no longer use MCP, `401` with `Bearer
  error="invalid_token"`, the same for every reason.
- A request over a limit gets `429` with `Retry-After` and, as its body, a JSON-RPC error for the request's `id` with
  code `-32000`, a message such as "Too many attempts. Try again in 2 seconds." and the seconds as `data.retryAfter`, so
  clients that only read the body know how long to wait too. MCP leaves the body of an HTTP error open.
- A holder's tokens make up to 50 requests a minute together, the whole minute at once if need be, or as many as
  `.limit(Limit::per_minute(120))` on the provider sets; past that they get `429` with `Retry-After`, the seconds until
  it may go on. Bodies are limited to 256 KB, and a browser's request from
  another origin gets `403`.
- A refused host or origin gets `403` with a JSON-RPC error for the request's `id`:
  `{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"The MCP endpoint doesn't answer for this host."}}`, or
  `origin`. In both, the `id` is `null` when the body can't be read or its `id` is neither text nor a whole number
  within a signed 64-bit integer (`i64`); the `401` that asks for a token and the `404` of a switched-off endpoint are
  no JSON-RPC answers.
- A request whose `Host` names neither the host in `APP_URL` nor `localhost`, `127.0.0.1` or `::1` gets `403`, in every
  environment, before anyone signs in: a page on another site that points its name at the server (DNS rebinding) is
  refused. Name more hosts with `.trust_hosts(["mcp.example.com", "*.example.org"])`, as for the framework's
  `trust_hosts`: a name, `*.` and a name for its subdomains, or `*` for every host; a port is left out, and a name
  outside ASCII is written in Punycode (`xn--…`), as clients send it. Behind a proxy the framework trusts
  (`trust_proxies`), the host it forwards counts; trust every sender with `trust_proxies(["*"])` only where the
  application is reachable through the proxy alone, as anyone else may then forward a host too. A refused request is
  logged with its host, or as unreadable, as a warning.
- A tool the token may not use answers exactly like one that doesn't exist.

## Signing in through OAuth

An agent can sign in in the browser instead of with a copied token, as the MCP authorization specification asks, through
an authorization server such as [laravel-rust-oauth](https://github.com/bastianhenneberg/laravel-rust-oauth). Name it,
and mount `routes` among the API routes without a prefix:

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

The endpoint then publishes its metadata at `/.well-known/oauth-protected-resource/mcp` (RFC 9728), with the server and
the scopes a client asks for to begin with, and a request without a working token gets `WWW-Authenticate: Bearer
resource_metadata="…", scope="…"`. The metadata names the abilities of the areas marked `.preselected()` and
`mcp:write`; the challenge names those areas alone, to read them, as MCP asks for the least a client needs. An area a
person ticks on purpose, such as one for the administration, isn't named, and a client gets it only by asking for it,
where its holder may give it. Without any area marked `.preselected()`, the metadata names `mcp:write` alone and the
challenge no scope, and a client's token reaches no area until its holder ticks one.

A client asks for writing when it needs it (MCP authorization, step-up). Its token, bound to the endpoint, without
`mcp:write`, also lists the tools that write in an area that is fully on, where its holder may grant `mcp:write`;
calling one gets `403` and `WWW-Authenticate: Bearer error="insufficient_scope", scope="<the token's abilities>
mcp:write", resource_metadata="…", error_description="…"` (RFC 6750 §3.1), with a JSON-RPC error for the request's `id`
that says the same in the holder's language (`Notice::NeedsWrite`). The tool doesn't run and nothing is logged; the
client signs in again, its holder consents to writing, and it calls the tool once more. Claude Code does so by itself;
Codex ends the call with "Insufficient scope" and gets writing with `codex mcp login <name> --scopes …` or from the
start, as it asks for the metadata's scopes. A token issued on a page keeps what it was given: one that only reads
doesn't see the tools that write. The server's tokens are bound to the endpoint's URL under `APP_URL`,
`resource(issuer)` of `APP_URL`, whatever host a request names, and work nowhere else; the tokens people issue
themselves keep working. Without `authorized_by` nothing of this exists.

When the application is its own authorization server, as with laravel-rust-oauth 0.13 or later in the same application,
name it with `.authorized_here()` instead of `authorized_by`, and give that server `laravel_rust_mcp_access::resource`
and the same hosts to trust:
`OAuthServiceProvider::new::<User>(laravel_rust_mcp_access::resource).trust_hosts(["*.tenants.example"])` next to
`.authorized_here().trust_hosts(["*.tenants.example"])`. A request to a host the application trusts, such as a tenant's,
then finds the endpoint as a resource of that host: its metadata, its challenge and the tokens it takes name that host,
written as the authorization server writes its issuer (`APP_URL`'s scheme, lower case, no dot at the end, a port only
when it isn't the scheme's own), and a token bound to one host works under no other. Every other host, the loopback ones
included, finds `APP_URL`'s. Under a host only one of the two trusts, a client finds no token that works. Under `*`,
every host a request names, the loopback ones included, is an issuer, and the endpoint a resource of its own there.

> [!WARNING]
> Name `*` only when something before the server has turned every other host away, as
[laravel-rust-multi-tenant](https://crates.io/crates/laravel-rust-multi-tenant) does with a host no tenant has.
Otherwise anyone who sends another `Host` has the server describe itself as that host, an attack on the `Host` header.

# Entrances for callers you check yourself

Some callers sign in with no token: the agents of a server the application trusts, which sign each request with a key
the two share, and act for a person of the application. For them the application opens an entrance of its own beside
`/mcp`, such as `POST /agents/mcp`. It is a type that implements [`McpEntrance`]: its name, its own list of tools, and
`caller`, which checks a request as it came, with its body untouched in `Request::content`, whatever its `Content-Type`
says, and its path as it arrived in `OriginalUri`, and answers who calls: a [`Caller`] made of the holder, the [`Agent`]
(whom it acts for, and its session) and how far it may act. Register it with `.entrance::<Agents>()` on the provider and
mount it with `entrance_routes::<Agents>(route, "/agents/mcp")` among the API routes.

```rust,no_run
# use laravel_rust_mcp_access::{McpAccessServiceProvider, McpEntrance};
# fn example<Agents: McpEntrance<Holder = User>>() { laravel::Application::configure().with_providers(|providers| {
providers.add(McpAccessServiceProvider::new(tools()).entrance::<Agents>());
# }).with_routing(|routing, _| {
routing
    .api(|route| {
        laravel_rust_mcp_access::routes::<User>(route);
        laravel_rust_mcp_access::entrance_routes::<Agents>(route, "/agents/mcp");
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

The entrance speaks the protocol as `/mcp` does, answers the same hosts and origins, takes bodies of up to 256 KB and is
gone while MCP is switched off. What differs:

- **The check first.** A request the application doesn't let in learns nothing but `403`, so the entrance checks in
  this order:
  1. The framework answers a body over 256 KB with `413` before the route runs, and a method other than `POST` with
     `405`. An entrance can't change what the framework does before the route: its `SpoofMethods`, which lets HTML
     forms send `PUT` or `DELETE`, reads the body of a request sent as `application/x-www-form-urlencoded` or
     `multipart/form-data`. Such a request may be refused there already, never let in: with `405` for a `_method` field,
     `413` for too many fields, `400` for a form cut off, `408` for a body that doesn't arrive. Have the callers send
     `application/json`, which reaches `caller` whatever the body holds.
  2. A host or an origin `/mcp` doesn't answer for gets `403`.
  3. `caller` checks the request before anything reads its body. A request it turns away gets `403` with a JSON-RPC
     error without an `id`, however its body is wrong: not JSON, a batch, a version the server doesn't speak, a header
     that contradicts the body.
  4. Only a caller it lets in hears the rest: `404` while MCP is switched off, then the limit, then what the protocol
     says about the request.
- **No challenge.** It never answers `401` and never sends `WWW-Authenticate`, as an MCP client that gets either starts
  to sign in with OAuth. A check that fails, with an error or a panic, turns the request away with `403` too, as it
  isn't known whom it would let in; an error other than `403` is reported. A tool that writes, for a caller that only
  reads, isn't offered; there is no step-up.
- **No `429` and no `5xx`.** Such a client gives up the connection on either. Past the entrance's `TIME_LIMIT`, 25
  seconds unless it says otherwise, what the request was doing stops, so a tool's change in the database rolls back,
  and the caller gets `200`: a call of a tool its error, `mcp-access.took_too_long` ("That took too long. Try again."),
  any other request a JSON-RPC error with code `-32000`. Only when the limit ends a call in the short moment after its
  transaction committed is the change there and logged although the client reads that it took too long: a tool an
  agent may call again is best idempotent, or the agent looks whether it is done before it tries again. The route
  takes the limit and 5 seconds from its own `Timeout`, in place of the application's, so the framework's `503`
  doesn't come first. A request that fails after the check is reported and answered alike, as `mcp-access.failed`: a
  tool's panic, which leaves a call that writes in the log as failed, and an error of the application's own, such as
  `may_reach` or a tool's `is_switched_on` that aborts with `401` or `429`. The limit covers the arrival of the body and
  the check too: a request that isn't through both by then is turned away with `403`.
- **Its own tools.** Only those of `tools()`, which may share types with `/mcp` but are listed apart; a tool of `/mcp`
  is unknown here, and one of the entrance unknown at `/mcp` unless it is there too. A tool still works only in an area
  the holder reaches through the agent, `may_reach(area, Reach::Agent(agent))`, and only reads where the area or the
  caller only reads. `may_use_mcp` isn't asked: whether the holder may call at all is for `caller` to answer.
- **Closed, with a reason.** A tool of the entrance the caller may not use now is missing from the list, and a call of
  it answers with `closed(holder, area)` as the tool's error (`isError`), such as where to switch the area on; without
  it, as for a tool that isn't there.
- **Its own limit.** Each entrance counts apart from `/mcp` and the others, per session of a holder (two holders'
  sessions of the same name count apart) or, without one, per holder: `LIMIT`, 50 a minute unless the entrance says
  otherwise. It counts only the session `caller` names with `Agent::in_session`, never the `Mcp-Session-Id` a client
  sends, which the client chooses itself: name one the check vouches for, such as one the caller's signature covers.
  Over it, the answer is `200`, as such a client gives up the connection on a `429`: a call of a tool gets the tool's
  error, any other request a JSON-RPC error, both saying how many seconds to wait in `retryAfter`.
- **The agent in the log.** Every call that writes is logged as `Origin::Agent`, with whom the agent acted for and its
  session, the principal kept to its first 256 characters and the session to its first 255.

## Who calls, for code that gets only the account

An agent acts as the person its entrance names, with that person's checks. Code deep in a call that gets only the
account, such as the `may` of another package's holder, learns who calls from [`current_caller`]:
`Some(CurrentCaller::Token(token))` at `/mcp`, `Some(CurrentCaller::Agent(agent))` at an entrance, and `None` outside an
MCP call, such as for a page in the browser. It is known from the moment the caller is, in the holder's `may_use_mcp`
and `may_reach`, in the tools and all they call, also in a task spawned with `laravel::task::spawn`; not yet in the
entrance's own `caller`, and not in a job a tool dispatches, also with `dispatch_sync`: check what the caller may do
before dispatching it. Keep a person's powers from the agents that act as them by asking for the agent:

```rust
use laravel_rust_mcp_access::{CurrentCaller, current_caller};
# struct User { is_super_admin: bool }

impl User {
    /// A super admin's powers, in the browser and through their tokens, but not for an agent acting as them.
    async fn has_super_powers(&self) -> bool {
        self.is_super_admin && !matches!(current_caller().await, Some(CurrentCaller::Agent(_)))
    }
}
```

Not by asking for the token: an agent calls without one, so `laravel_rust_api_tokens::current_token()` is `None` for
it, as in the browser, and a check such as `current_token().await.is_none_or(..)`, which keeps the powers to the browser
and to tokens that may have them, gives them to every agent that acts as a super admin.

**`token_can` doesn't limit a call over MCP.** The framework's `user.token_can("posts:write")`, such as in a policy a
tool shares with a route, answers `true` in every tool, whatever the token may: the framework knows of a token only
behind its own guards, and the endpoint checks its callers itself, before any guard. Behind `ApiTokenGuard`, the same
policy does ask the token. So in what a tool calls, ask the token itself: `McpRequest::token()` or, without the request,
`CurrentCaller::Token(token)`, each with `token.can(ability)`. The areas and `mcp:write` are checked before a tool runs
and need no such check.

# Tools

A tool implements `Tool<User>`: its name (`area_action`), its area, its `Effect`, a description in the user's language,
the JSON Schema of its arguments, and `call`. Derive the schema from the arguments' type, so it can't name other fields
than the tool reads:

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

Check the same policy as the page's handler before reading the arguments, then read them with `arguments::<T>()`, which
applies `T`'s rules as a form would (rules that need a request, such as `current_password`, don't run): a field left out
gets its rule's message, such as "The enabled field is required.", and a value its rules let through but its type can't
take gets `ARGUMENTS_UNREADABLE` under that field. A field that no `arguments` reads during the call and the tool's
`input_schema` doesn't name, such as a misspelled one, gets `ARGUMENT_UNKNOWN` under its own name once the tool is done,
instead of a change that silently didn't happen: only where the tool would otherwise succeed, so its policy and its
record come first, and what a tool that writes did is rolled back with the rest of its transaction, the jobs, events and
mail it dispatched included. A tool that does what that transaction doesn't undo, such as writing to another database or
calling another service, calls `refuse_unknown_arguments()` after its last `arguments` and before it does so. A tool
whose schema sets `additionalProperties` to anything but `false`, or has `patternProperties`, takes any field. Only the
fields of the call itself are checked, not those inside one of them. `schema::<T>()` says `additionalProperties: false`.
`arguments` takes no enum: a tool that reads one from the arguments itself has the fields checked by its schema, where
those of the variant sent, and of no other, may be sent.
Arguments that aren't an object, `null` included, are refused by the protocol with `-32602` before any tool is looked
up, so they tell nothing about which tools there are; leave `arguments` out for none. Errors become the client's answer.
A `4xx` turns the call away and is logged as denied, not reported: the client reads the reason it gives, such as
`abort_with(409, "The invoice is paid already.")` or `Access::deny(…)`, when the framework shows a client the same
words, never the context added on its way, a cause or an error of the database; without a reason it reads the package's
words, `mcp-access.not_found` for `404`, `mcp-access.forbidden` for `403` and `mcp-access.refused` for any other. `429`
from `laravel::rate_limit` tells how long to wait, in the text and as `structuredContent.retryAfter`, and `InvalidInput`
the messages by field. Anything else, a `401` included, is an internal error, which is reported and not shown.

A tool that reads answers at most 1 MiB, as JSON. A larger answer stays with the server, which logs a warning with the
tool's name, and the client gets `mcp-access.too_large` in its place, which asks for less, such as with a filter or a
smaller page: a model would fill its context with it. Give a tool that may list much a page or a filter. A tool that
writes answers in full, since what it did is done.

The effect is what a call does: `Effect::Reads`, `Creates` (something new on every call, such as a record or a mail),
`Updates` (sets something to what the arguments say) or `Deletes`. Tokens without `mcp:write` see only tools that read
(unless their client may ask for writing, see [Signing in through OAuth](#signing-in-through-oauth)), every call of the
others is logged, and clients learn from it whether a tool is read-only, may overwrite or remove something, and may be
called twice safely (`readOnlyHint`, `destructiveHint`, `idempotentHint`), so they ask the user only when it matters.
Every tool says `openWorldHint: false`: it works on the application's own data, not on an open world such as a web
search.

A tool another package brings, such as an audit log's, is there only while that package is switched on: its
`is_switched_on` says so, and while it says no the tool is missing from `tools/list` and a call answers as for a tool
that doesn't exist. Your own tools are there by default.

`call` also gets the request the call came in, as `McpRequest`, with who sent it: `called_by()` is
`CalledBy::Token(&ApiToken)` for a client with its token at `/mcp` and `CalledBy::Agent(&Agent)` for an agent at one of
the application's entrances. A tool that treats them differently `match`es on it, so the compiler asks it to answer
both; `token()` and `agent()` give the one or `None`, and code the tool calls that gets no request asks
[`current_caller`](#who-calls-for-code-that-gets-only-the-account). Its `extract::<T>()` gives what a handler would get
as a parameter of type `T`, such as `Passwords<User>` to send a link.

# The log

A tool that does more than read runs in a transaction together with its entry in `mcp_actions` (`McpAction`), and a call
that fails is logged after the rollback. When the database ends that transaction for a conflict with another call at the
same time (a deadlock, a serialization failure, a lock it waited for in vain, a row changed since it was read on MySQL
and MariaDB, or a busy database on SQLite), the server runs the call again from the start after a short pause, up to
three attempts in all, and then answers `mcp-access.conflict`, which asks the client to try again; the log keeps that
call as failed. So a writing tool may run more than once for one call: what it does in the database rolls back with each
attempt, but what it does elsewhere, such as sending a mail or calling another service, belongs in `db::after_commit`,
which runs once, after the call is done. A tool's own `db::transaction_with_attempts` runs only once inside the call's
transaction: the server's attempts take its place. A conflict the database reports only after waiting, such as a lock
waited for until its timeout, is waited for on each attempt, and a limit the tool counts itself outside the database
counts each attempt. The entry keeps only the arguments the tool's schema declares, without secrets, after Rails'
`filter_parameters` and the OWASP Logging Cheat Sheet. A field is secret by the list this author's packages share in
`laravel-rust-support` (`is_secret_name`), whatever the case and with `-` and `.` read as `_`: when its name contains
`passw`, `passphrase`, `secret`, `token`, `crypt`, `credential`, `authorization`, `bearer`, `cookie`, `certificate`,
`signature`, `session`, `sessid`, `api_key`, `apikey` or `private_key`; when one of its words is `pwd`, `otp`, `totp`,
`pin`, `jwt`, `salt`, `ssn`, `cvv`, `cvc`, `sid`, `dsn` or `mnemonic`; or when it ends in the word `key` or `code`
(`privateKey`, `recovery_codes`), but not after a word such as `primary`, `sort`, `zip` or `status`. So is a field of
the application's `secret_fields(..)`, one the tool names in `secret_arguments()` by its whole name, such as
`&["iban"]`, read as the shared list reads names, and one its schema marks `writeOnly`, which `schema::<T>()` does for a
field `T` skips when serializing (`#[serde(skip_serializing)]`), at any depth and behind a `$ref`. Its texts and numbers
become `[removed]`, nested ones included, while `true`, `false` and `null` stay, so a switch such as `password_reset`
still shows. Within a secret, a key its schema doesn't name as a field, such as a map's, which may be an address or a
code itself, becomes `[removed] 1`, `[removed] 2` and so on. Long texts are shortened and anything above 4 KB is
replaced by its size. The package keeps entries for 365 days and deletes older ones every day at 03:41 UTC with
`mcp-access:prune`, which it schedules itself, on one runner: set `.keep_log_for(90.days())` and
`.prune_daily_at("02:15")` on the provider for others. `prune(before)` deletes the entries made before `before`; one
made exactly then stays.

A change a person makes in the browser to a holder who works only through tokens belongs in the same log, so that it
tells the whole story of that holder: `record_from_browser(&me, &holder, "service_accounts_update", arguments)` writes
an entry made by `me`. Its arguments are kept as a tool's are, but with no schema to read, only the names of secrets
count: keep any other secret out of them. Where an entry came from is its `origin()`: `Origin::Token` with the token's
id and name, `Origin::Browser` with who made it, or `Origin::Agent` with whom an agent at one of the application's
entrances acted for and its session; `Origin::Unrecorded` is a change in the browser that 0.1 logged without who made
it. Each is kept in columns of its own, and the table refuses an entry with more than one, or with only part of one, so
no argument of a tool can pass for another.

A tool that only stores a suggestion for a person to confirm, rather than doing what was asked, calls
`request.mark_as_suggested()`: its call is logged as `Outcome::Suggested` instead of `Outcome::Done`, and the pages show
it as such.

# Looking after tokens

The token pages ask your application, through the `McpAdministration` you hand to `administered_by`, before they read
any filter or touch any token:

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

- `visible` says whose tokens and entries a person may learn of: `Everyone`, everyone's `Except` holders a query
  selects, or `Only` some. The lists, their counts and their filters leave out everyone else.
- `Holder` is the API tokens' `Holder`, re-exported here: `<kind>:<id>`, the same in every package built on tokens.
- `describe` names the holders on a page. One it leaves out is left out of the page, and revoking its tokens, or asking
  for it by id, answers `404`; one it describes with `may_revoke: false` shows without the button, and revoking answers
  `403`. Whether they may revoke is only asked with `Asking::Revoking`: the log asks `Asking::Names` and needn't pay for
  it.
- `holder_kinds` has a default, too: tokens of every kind of holder count. Where your application issues API tokens to
  others than those `describe` knows, such as its devices, name the kinds it does know, such as
  `Some(vec![USER, "service_account"])`. Otherwise the list counts and pages the others' tokens with the rest and leaves
  them out only then: its total is too high, and a page may be empty.
- `may_name_without_tokens`, `kind_label`, `made_by` and `revoked` have defaults: a filter keeps a holder's name only
  while it holds a token, a holder has no kind next to its name, the log shows who changed something in the browser by
  their name (`made_by` is asked once for every such person on a page), and nothing else happens on revoking.
- `confirm_opening` has a default, too, which asks for nothing. Answer it to have the password confirmed again before
  the settings page opens something: switches MCP on, or an area to a state that lets tokens do more. Whoever takes over
  an open session then can't open what was closed; closing never asks. With `laravel-rust-authentication`, return `None`
  while `Sudo::current(request.session()?, admin)` has a confirmation, and `sudo::required(request).map(Some)`
  otherwise. What it returns is the answer to the request, and nothing is stored. It runs in the transaction of the
  change, as what opens something is decided on the switches as the last change left them. The console and
  `McpSettings::save` don't ask.
- `revoked` is called in the transaction that revokes, and only for what this request revoked: a log entry it writes is
  stored with the revocation or not at all, and when it fails, the tokens keep working. Send a mail from
  `db::after_commit` there.

A holder appears in URLs and filters as `<kind>:<id>`, such as `user:5`; anything else doesn't parse, with
`InvalidHolder`.

# Tokens

`issue(&user, NewToken { name, access, areas, expires_in_days })` issues an API token for MCP clients and returns it
once in plain text. Prove first that whoever asks is the user, such as with their password. `access` is `Access::Read`
or `Access::ReadWrite`, `areas` the areas it reaches, and without `expires_in_days` it works as long as the API tokens
give a token. Its errors are `AREAS_REQUIRED` and `AREA_CLOSED` under `areas` (an area the holder may not reach or
grant, or switched off), `WRITE_CLOSED` under `access`, and the API tokens' own, such as for the name or too many
tokens, and `ISSUING_THROTTLED` under `name` beyond the limits of the API tokens'
[`IssuingLimit`](https://docs.rs/laravel-rust-api-tokens/latest/laravel_rust_api_tokens/struct.IssuingLimit.html), which
`issue` counts in a request too. The package's errors are
English sentences and come with a German translation, which the framework uses while the current language is German;
for another language, or your own wording, add the English text to your application's `lang/<locale>.json`, which wins
over the package's. `offered_to(&user)` lists the areas
a user may give a new token, `reaches(&user, &token, area)` whether a user's `ApiToken` reaches an area, `access_of` and
`is_connected` tell about a token, and `ListedToken` is a token as a page shows it, with the URL that revokes it. Its
`every_area` says that it was given every ability (`*`), so it reaches every area its holder may, also one added later.
`ListedToken::all::<Area>(user.tokens().await?, |token| route!(destroy, token))` lists a holder's tokens and reads the
clients that last used them in one query, however many there are; `last_clients_of(&tokens)` gives those clients' names
by token id for a list of your own, such as a tool's. `McpRequest` keeps the token's secret and its request's headers
out of its debug output.

# Events

Switching MCP on or off, or an area's state, dispatches `laravel_rust_mcp_access::events::McpSettingsChanged` with the
switches before and after, inside the transaction that stores them, and only when something changed: from the settings
page, `McpSettings::save` and the `mcp-access:enable` and `mcp-access:disable` commands alike. Listen with
`#[listener(at_dispatch)]` to act in the same transaction, such as to write an audit log entry; compare the two with
`is_enabled()` and `state(area)` for each of your areas. The event doesn't say who switched: the listener runs in the
request or command that did, and reads that from there. Tokens are API tokens: laravel-rust-api-tokens tells when they
are issued and revoked, also when the overview revokes one or all of a holder's.

# The routes

| Method | Path | With `ui` | As JSON |
| --- | --- | --- | --- |
| POST | `/mcp` | – | the endpoint, among the API routes |
| GET | `/mcp/settings` | the settings page | the switches and every area with its state |
| PATCH | `/mcp/settings` | back to the page, with a toast | the switches as stored, or 409 |
| PUT | `/mcp/settings` | back to the page, with a toast | the switches as stored |
| GET | `/mcp/tokens` | everyone's tokens | the tokens with their filters and pages |
| DELETE | `/mcp/tokens/{api_token}` | back, with a toast | 204 |
| DELETE | `/mcp/holders/{kind}/{id}/tokens` | back, with a toast | 204 |
| GET | `/mcp/actions` | the log | the entries with their filters and pages |

`routes` mounts `/mcp`, `admin_routes` the token pages and `settings_routes` the settings.

Both take `{ "enabled": true, "areas": { "notes": "read_only" } }`; a name no area has is ignored. `PATCH` moves only
the switches it names, as the settings page does. `PUT` replaces them all: `enabled` is required and an area not named is
on, so a client that read them a while ago undoes what someone else switched off since.

With `PATCH`, `enabled_seen` and `areas_seen` say how the client saw these switches before. One sent as it was seen
isn't moved, so a form may send all its fields. One that someone else moved to another state meanwhile is left as it
is: nothing is stored, and the answer is `409` with `SETTINGS_CHANGED`, or the page as it stands now with a toast.

A change that opens something, with either of them, gets what your `confirm_opening` answers until it is confirmed.

A client that asks for JSON (`Accept: application/json`) always gets JSON.

# Console

| Command | What it does |
| --- | --- |
| `laravel mcp-access:log [--limit <n>]` | Shows the latest entries of the log. |
| `laravel mcp-access:enable` / `laravel mcp-access:disable` | Switches MCP on or off. |
| `laravel mcp-access:prune` | Deletes the log's entries past the time it keeps them; scheduled daily by the package. |
| `laravel mcp-access:ui` | Writes the pages into `resources/js` (with `ui`). |

Tokens are issued, listed and revoked with the API tokens' commands, such as `laravel api-tokens:issue <user> Laptop
--ability notes --ability mcp:write`. A token issued there reaches no more than its user may grant, like one issued on a
page.

# Without Inertia

Leave the `ui` feature off: the endpoint and its tools don't need it, the routes of the settings and of looking after
tokens answer JSON (see [The routes](#the-routes)), and the core's Rust functions serve pages of your own. A user's
tokens, in a plain HTML view `resources/views/tokens/index.html`, and a new one shown once:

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

For everyone's tokens and the log, `oversight::tokens::list` and `oversight::actions::list` take the `Visible` your
`McpAdministration` answers and a filter, as the pages do.

# TypeScript

With the `typescript` feature, the types a page shows implement [ts-rs](https://crates.io/crates/ts-rs)'s `TS`. A page
struct of [laravel-rust-wayfinder](https://crates.io/crates/laravel-rust-wayfinder) can then hold them, and
`wayfinder:generate` writes their TypeScript next to the page's:

```rust,no_run
# #[cfg(feature = "ui")]
# mod example {
use laravel_rust_mcp_access::{ListedToken, OfferedArea};
use laravel_rust_wayfinder::Page;

#[derive(Page)]
#[page("profile/Edit")]
struct Edit {
    tokens: Vec<ListedToken>,
    areas: Vec<OfferedArea>,
}
# }
# fn main() {}
```

In TypeScript their names begin with `Mcp`, as the package's own pages call them, so they don't clash with types of the
same name elsewhere, such as an application's `Access`:

| Rust | TypeScript |
| --- | --- |
| `ListedToken` | `McpToken` |
| `ListedAction` | `McpActionEntry` |
| `OfferedArea` | `McpArea` |
| `Access` | `McpTokenAccess` |
| `Outcome` | `McpActionOutcome` |
| `AreaState` | `McpAreaState` |
| `oversight::Direction` | `McpDirection` |
| `oversight::tokens::TokenStatus`, `TokenSort` | `McpTokenStatus`, `McpTokenSort` |
| `oversight::actions::ActionSort` | `McpActionSort` |

Timestamps are `string`, as serde sends them; a logged call's `arguments` are any JSON, `JsonValue`. That name is
ts-rs's own for `serde_json::Value`, without the `Mcp` prefix: a crate that brings it through ts-rs too declares it
alike, but a type of your own called `JsonValue` clashes with it, so name yours otherwise. ts-rs is part of the public
API with this feature on: a new major version of ts-rs comes with a new minor version of this crate. Without the feature
nothing of it is built.

# Updating

After `cargo update`, run `laravel mcp-access:ui` with `ui`, so the pages in `resources/js` match the new version;
`assert_ui_current` fails until you do. Then `laravel wayfinder:generate`, for their props.

# Limitations

- **Switches broken before their first read.** That area states were stored at all is noted by the first read through
  `McpSettings` (the settings page, issuing a token, any MCP request). States stored without such a read, only by
  `feature::all()` or by 0.1.1 and earlier, that break or are deleted before one count as never stored and open every
  area; so do states that are deleted while the note itself is no longer JSON. Closing this would need the framework's
  feature store to write a value and its note together, which it doesn't offer publicly.
- **The upgrade from 0.1 undoes itself only on PostgreSQL and SQLite.** There it runs in one transaction, and on
  PostgreSQL it moves the sequence beyond every id an MCP token ever had. MySQL and MariaDB commit each change of a
  table at once, so an upgrade that fails halfway stays halfway: one that stopped at the log's check, as up to 0.2.2,
  finishes when `laravel migrate` runs again, any other has to be finished by hand. On MySQL, MariaDB and SQLite a new
  token may get the id of a token revoked last in 0.1. That id opens nothing, as the old secret doesn't match the new
  token, and the log had already let go of it.
- **On MySQL and MariaDB the log's table doesn't check `token_id`.** They refuse a check on a column whose foreign key
  sets it to null, so there the table checks only that an entry came from a token or from the browser, not both. That
  `token_id` stands only with a call through a token is kept by the package, which writes the log in no other way; a row
  the application writes with its own SQL could carry a token's id beside an entry from the browser, and the log page
  would then list it under that token.
- **The tokens' limits are the API tokens'.** Throttling, lookups at once and the token limit hold as
  `laravel-rust-api-tokens` describes them, with its own limitations.
- **No sessions, no notifications.** The endpoint answers each request on its own; it sends nothing unasked.
- **Clients from mid-2025 on.** Protocol version 2025-03-26 isn't offered: a client that speaks only that one, such as
  one built on the TypeScript SDK before 1.13, gets 2025-11-25 back from `initialize` and stops there with its own
  message. A request after `initialize` without `MCP-Protocol-Version`, for which the specification has a server assume
  2025-03-26, is answered in 2025-06-18, the oldest version the server speaks.
- **The switch holds `true` or `false`.** The framework counts any other value stored for `mcp-access` in the `features`
  table as on, and replaces one that isn't JSON with the default, on. Change the switch only through the package or
  `laravel::feature`, never by hand in the table.
