# Laravel Rust MCP Access

MCP for applications built with [Laravel for Rust](https://laravel.com/rust/docs): clients such as Claude Code sign in with an API token of [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens) and act as its holder. A token never does more than its holder, reaches only the areas its owner chose, and every call that changes something is logged.

This is a community package. It is not made, maintained or endorsed by Laravel. Deutsch: [README.de.md](https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/README.de.md).

**Early release.** This package is young, and its API may still change before 1.0. Versions follow semver: a change that breaks your code comes with a new minor version (0.x) and a note in CHANGELOG.md. It is already in use in a real application. Report vulnerabilities privately as described in [SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/SECURITY.md).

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
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

- **A token is its holder.** It reaches only the areas its owner chose and still may reach and grant, and in those only what the holder may do there themselves, which your application decides with its own permissions.
- **API tokens.** Issued, stored, checked and limited by `laravel-rust-api-tokens`: hashed, with a checksum, an expiry and limits on guessing. Each area is one of their abilities, and changing things another one, `mcp:write`.
- **Tools are your pages.** Each tool does what a page of your application does, through the same code and the same policy; its arguments' schema comes from their type, and what doesn't fit is named field by field.
- **Everything that changes is logged,** in the same transaction, without passwords, keys and other secrets.
- **Switches for the installation.** MCP as a whole, and each area on, reading only or off, on the package's settings page, as JSON or in the console.
- **Everyone's tokens at a glance.** Pages with every token and the log, filtered, sorted and paged by the server, showing each person only the holders your application lets them see. The token page lists every API token of the application, not only those issued for MCP, as `laravel-rust-api-tokens` stores them all alike: whoever looks after MCP sees and revokes the others too.

## Requirements

- Rust 1.99 or newer
- `laravel-rust` 0.3 with a database driver, and the `features` table (`laravel::feature::table!()`), where the switches are kept
- `laravel-rust-api-tokens` 0.6, set up as its README says, for the same holder type
- With `ui`: `laravel-rust-wayfinder` 0.3.2 or newer in the application, with its `WayfinderServiceProvider`, for the pages' types
- `schemars` 1, to derive the schema of your tools' arguments
- A `users` table, or whatever holds your tokens. PostgreSQL, MySQL 8.4, MariaDB 11.8 and SQLite are tested.

| Feature | Default | What it does |
| --- | --- | --- |
| `ui` | no | The pages for tokens, the log and the settings, rendered with Inertia, their props typed in Rust for `wayfinder:generate`, and `laravel mcp-access:ui`. Without it the same routes answer JSON. Brings `typescript`. |
| `typescript` | no | `ts_rs::TS` for the types pages show, such as `ListedToken`, so a page of yours that passes them on is typed too (see [TypeScript](#typescript)). |

## 1. Install

```sh
cargo add laravel-rust-mcp-access                # the endpoint, tokens, log and JSON routes
cargo add laravel-rust-mcp-access --features ui  # with the pages
```

With `ui`, run `laravel mcp-access:ui` afterwards: it writes the pages into `resources/js` (see [Pages](#pages)).

The pages are built from your application's [shadcn/ui](https://ui.shadcn.com) components `badge`, `button`, `checkbox`, `dialog`, `field`, `input`, `label`, `radio-group` and `switch`. While one is missing, the command writes nothing and names the ones to add:

```sh
npx shadcn@latest add badge button checkbox dialog field input label radio-group switch
```

## 2. Register the provider

Declare the areas a token may be limited to as an enum, in the order your pages show them. Each area is an API token ability, so a misspelled name stops the build:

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
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

`abilities::<Area>()` hands the API tokens every area and `WRITE` (`mcp:write`), which lets a token change things; add your application's own abilities next to them. The labels may be keys of your translations. `secret_fields(["iban"])` keeps more fields out of the log. How many tokens a holder may have, how long they work and how many guesses an address may make are the API tokens' settings. The application doesn't boot with two areas or two tools of one name.

## 3. Migrate

```sh
laravel migrate
```

This creates `mcp_actions` and `mcp_token_clients`, which keeps the client that last used a token; the tokens are in the API tokens' `api_tokens`. Coming from 0.1, read [Upgrading from 0.1](#upgrading-from-01) first.

## 4. Connect users

Implement `HasApiTokens` for whoever holds tokens, usually your user model, as the API tokens' README shows, and `McpHolder` on top:

```rust,no_run
use laravel_rust_api_tokens::{Ability, HasApiTokens};
use laravel_rust_mcp_access::{McpHolder, Reach, WRITE};

impl HasApiTokens for User {
#     type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) }
    // find_token_holder, token_holder_id, may_use_tokens... as for any API token, and whether the user may give a
    // token an ability:
    // changing things unless a guest, an area where they reach it.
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
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# fn main() {}
```

A token reaches an area while it has the area's ability and its holder may still reach the area and grant the ability, both asked on every request, so taking a permission away takes it from the user's tokens at once. `may_reach` has no default: `may_grant` grants everything unless you say otherwise, so an application that forgot it would open every area to everyone. Likewise `mcp:write`: a holder whose `may_grant` refuses it issues only tokens that read, and their tokens stop writing. `laravel_rust_mcp_access::may_grant` answers the areas by `may_reach`, so whatever offers abilities from `grantable`, such as the consent page of an authorization server, offers only the areas the holder reaches.

`Reach` tells `may_reach` how it is asked: `Reach::Granting` to give the area, on the token form, a consent page and the pages that list the areas, and `Reach::Through(token)` for a request that came with that token. An application that holds some tokens to less than their holder answers by the token, such as a token made before its holder became an administrator, which keeps out of the administration:

```rust,no_run
# use laravel_rust_mcp_access::Reach;
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) }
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

Every API token of the application counts, whatever it was issued for: one with an area's ability, or with `*`, reaches the area as far as its holder may, and one without any reaches nothing. An ability is known by its name alone, so an application ability given later under the name of an area you dropped comes back to life in the tokens that still carry it.

`speaking`, `translate` and `translate_errors` are optional: they run a request in the user's language and translate what the package tells a client (`Notice`, with keys such as `mcp-access.not_found`, among them `mcp-access.needs_write`, the request to sign in again with writing) and validation messages. `Notice::ALL` lists one of each, for a test of yours that every one is translated. `mcp-access.try_again_in`, the time to wait, is a plural message: translate a notice with a `count()` by it, such as `trans_choice(notice.key(), count, ())` with `laravel-rust-localization` 0.4 or 0.5, which fills in `:count` (`{"one": "… in :count second.", "other": "… in :count seconds."}`).

Log entries keep the holder's kind and key rather than a foreign key, so the log stays readable after an account is gone. Revoke an account's tokens with it, as the API tokens' README says.

Users needn't be the only holders. Another kind, such as a service account that works only through tokens, implements both traits too, with its own `holder_kind`. An enum over both kinds, implementing them by asking whichever it is, is then what the endpoint and the tools work with (`routes::<Actor>`, `Tool<Actor>`).

## 5. What only your application knows

Your tools, who may look after MCP, and whose tokens they see. Mount the endpoint among the API routes, which keep no session and check no CSRF token, and the token pages and the settings under the prefixes of your choice. They bring their guard with them: `Authenticate`, and `404` for whoever your `McpAdministration` turns away:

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
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

Who may open the token pages (`may_oversee`) and the settings (`may_switch`), whose tokens and log entries each person there sees, and whose tokens they may revoke, your application answers through `McpAdministration` (see [Looking after tokens](#looking-after-tokens)). An application whose only holders are its users and where everyone looks after just their own tokens hands in `OwnTokens`:

```rust,no_run
# use laravel_rust_mcp_access::{McpAccessServiceProvider, OwnTokens};
# fn example() { let _ =
McpAccessServiceProvider::<User>::new(tools()).administered_by(OwnTokens::<User>::new())
# ; }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

Without either, the token pages and the settings answer `404` to everyone.

## 6. Switch it on

The endpoint answers while the feature flag `mcp-access` is on, and it is from the start. Switched off, MCP is gone: the endpoint and the token pages answer `404`, as a path that doesn't exist, `menu()` lists only the settings, which stay to switch it on again, and the log records nothing. What is stored stays: tokens, log and areas are all there again once it is back on:

```rust,no_run
# async fn example() -> laravel::Result<()> {
laravel::feature::deactivate(laravel_rust_mcp_access::endpoint).await?;
# Ok(()) }
# fn main() {}
```

`laravel mcp-access:disable` and `laravel mcp-access:enable` do the same, and so does the settings page, the one page of the package that stays while MCP is off, so that it can switch MCP on again. A token is revoked while MCP is off on the API tokens' page.

Apart from the switch, the settings keep each area on, to reading only, or off (`McpSettings`, stored under `mcp-access_areas`). Switching MCP off and on again leaves them as they were. The settings page shows the areas the application declares; saving it keeps the state stored for an area it doesn't declare, such as one of a module a build of the application leaves out, so a later build with that area finds it as it was left. A state this version can't read, such as one a newer version or a hand wrote, switches its area off, and states stored as anything but a map, switched off as a flag, not stored as JSON or deleted switch every area off, with a warning in the log, until the settings are saved. Saving them then keeps only the areas the page shows: the states of areas the build doesn't declare can't be read either, so a later build finds those areas on, as 0.6.0 did. States not stored as JSON or deleted are replaced by `"unreadable"` on the first read, which keeps every area off; the others stay as they are. Only where no states were ever stored is every area on. `mcp-access_areas_stored` notes that some were, set by the first read through `McpSettings` (the settings page, issuing a token, any MCP request), also for states an earlier version stored. Until then, states that break or are deleted count as never stored and open every area: an application that reads only `feature::all()`, as for its shared features, stores the states without the note.

`laravel_rust_mcp_access::menu().await?` lists the package's pages you mounted, for your menu, with their label key, link and flag, and only the settings while MCP is off. Show the token pages to whom `may_oversee` lets in, and the settings to whom `may_switch` does.

## Pages

With the `ui` feature the pages come with the crate. Run `laravel mcp-access:ui` after installing and after every update: it writes them to `resources/js/pages/vendor/mcp-access` and `resources/js/vendor/mcp-access`, replacing what an earlier version wrote, and Vite builds them with your own pages. Check the files in.

The command replaces and removes only files that start with its line `// Generated by laravel-rust-mcp-access …`. A file of your own where a page goes, or a symbolic link on the way, stops it before it writes anything, with a message naming the path; a file of your own in those folders stays where it is.

So that no update goes unnoticed, add a test:

```rust,no_run
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_mcp_access::assert_ui_current("resources/js");
}
# fn main() {}
```

Until the copy matches the crate, it fails with a message that names the files and ends in ``Run `laravel mcp-access:ui`.``

The pages read their props from `@/wayfinder/pages`, which `laravel wayfinder:generate` writes from the package's Rust types; their names begin with `Mcp`. Run it after `laravel mcp-access:ui`, and after every update.

The pages import shadcn/ui's components from `@/components/ui`, where shadcn puts them in every application, and bring their own page header, form sections and dialogs. Their lists are drawn by your application's table, so they look like all of your lists: render the package's pages and components inside `McpAccessUi` and hand it your table.

```tsx
import { McpAccessUi } from '@/vendor/mcp-access/ui';

<McpAccessUi DataTable={DataTable}>{page}</McpAccessUi>
```

`DataTable` takes `McpTableProps` from the same file: columns, rows, a label, the text for no rows, and with `query` and `pages` the server sorts, filters and pages the list. Its `filters` come as data, `McpTableFilter`, a choice among options or a day, so your table draws them with its own filter controls. The pages also need `react` 19 and `@inertiajs/react` 3.

After a change the package flashes a toast, `flash.toast`, whose `message` is a key of its wording, such as `mcp-access.tokens.revoked`. A toast shows on whichever page the change leads to, so the wording of the toasts alone is in `@/vendor/mcp-access/toasts` (`toasts`, by language), small enough to load with every page; the rest of the wording comes with the pages. Look a toast's key up there when your translations have none.

Besides the pages for the tokens, the log and the settings, `vendor/mcp-access/components/McpTokens` has `McpTokensSection`, a user's own tokens with a dialog for a new one and the new token shown once, and `McpTokenList` for an administrator's list. `vendor/mcp-access/components/McpActions` has `McpActionLog`, the log of what tokens did, and `McpActionsSection`, a user's own last entries. The package brings its wording in German and English (`vendor/mcp-access/i18n`); any text can be overridden under the same key in the translations your pages share.

## The endpoint

`POST /mcp` speaks Streamable HTTP without sessions and always answers with JSON. It offers `tools/list` and `tools/call` in protocol version 2026-07-28 and, for older clients, in 2025-11-25 and 2025-06-18. Each request is checked by the rules of its version:

- 2026-07-28 (`server/discover`): each request names its version and the client's capabilities in `_meta`, and its headers `MCP-Protocol-Version`, `Mcp-Method` and, for `tools/call`, `Mcp-Name` (plain or as `=?base64?…?=`) say what the body says, each sent once. Otherwise it gets `400`: `-32020` for a header, `-32602` for `_meta`. Every result names the server in `_meta` as your application's `APP_NAME`, and `tools/list` may be kept only by this token's client and not past the moment (`ttlMs: 0`, `cacheScope: "private"`), because the areas and switches decide what is in it.
- 2025-11-25 and 2025-06-18 begin with `initialize`; every request after it names its version in `MCP-Protocol-Version`.
- A version the server doesn't speak gets `400` with `-32022`, the versions it speaks and the one requested. A body that isn't JSON gets `400` with `-32700`.

- The token is checked by the API tokens, with their limits: at most 30 failed tokens a minute per address and 100 looked up at once, a token in the URL or more than one `Authorization` header refused. A missing token gets `401` with `WWW-Authenticate: Bearer`; a wrong or expired one, or one whose holder may no longer use MCP, `401` with `Bearer error="invalid_token"`, the same for every reason.
- A request over a limit gets `429` with `Retry-After` and, as its body, a JSON-RPC error for the request's `id` with code `-32000`, a message such as "Too many attempts. Try again in 2 seconds." and the seconds as `data.retryAfter`, so clients that only read the body know how long to wait too. MCP leaves the body of an HTTP error open.
- A holder's tokens make up to 50 requests a minute together, the whole minute at once if need be; past that they get `429` with `Retry-After`, the seconds until it may go on. Bodies are limited to 256 KB, and a browser's request from another origin gets `403`.
- A refused host or origin gets `403` with a JSON-RPC error for the request's `id`: `{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"The MCP endpoint doesn't answer for this host."}}`, or `origin`. In both, the `id` is `null` when the body can't be read or its `id` is neither text nor a whole number within a signed 64-bit integer (`i64`); the `401` that asks for a token and the `404` of a switched-off endpoint are no JSON-RPC answers.
- A request whose `Host` names neither the host in `APP_URL` nor `localhost`, `127.0.0.1` or `::1` gets `403`, in every environment, before anyone signs in: a page on another site that points its name at the server (DNS rebinding) is refused. Name more hosts with `.trust_hosts(["mcp.example.com", "*.example.org"])`, as for the framework's `trust_hosts`: a name, `*.` and a name for its subdomains, or `*` for every host; a port is left out, and a name outside ASCII is written in Punycode (`xn--…`), as clients send it. Behind a proxy the framework trusts (`trust_proxies`), the host it forwards counts; trust every sender with `trust_proxies(["*"])` only where the application is reachable through the proxy alone, as anyone else may then forward a host too. A refused request is logged with its host, or as unreadable, as a warning.
- A tool the token may not use answers exactly like one that doesn't exist.

### Signing in through OAuth

An agent can sign in in the browser instead of with a copied token, as the MCP authorization specification asks, through an authorization server such as [laravel-rust-oauth](https://github.com/bastianhenneberg/laravel-rust-oauth). Name it, and mount `routes` among the API routes without a prefix:

```rust,no_run
# use laravel_rust_mcp_access::McpAccessServiceProvider;
# fn example() { laravel::Application::configure().with_providers(|providers| {
providers.add(McpAccessServiceProvider::<User>::new(tools()).authorized_by("https://example.com"));
# }).with_routing(|routing, _| {
routing.api(laravel_rust_mcp_access::routes::<User>).api_prefix("");
# }); }
# #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

The endpoint then publishes its metadata at `/.well-known/oauth-protected-resource/mcp` (RFC 9728), with the server and the scopes a client asks for to begin with, and a request without a working token gets `WWW-Authenticate: Bearer resource_metadata="…", scope="…"`. The metadata names the abilities of the areas marked `.preselected()` and `mcp:write`; the challenge names those areas alone, to read them, as MCP asks for the least a client needs. An area a person ticks on purpose, such as one for the administration, isn't named, and a client gets it only by asking for it, where its holder may give it. Without any area marked `.preselected()`, the metadata names `mcp:write` alone and the challenge no scope, and a client's token reaches no area until its holder ticks one.

A client asks for writing when it needs it (MCP authorization, step-up). Its token, bound to the endpoint, without `mcp:write`, also lists the tools that write in an area that is fully on, where its holder may grant `mcp:write`; calling one gets `403` and `WWW-Authenticate: Bearer error="insufficient_scope", scope="<the token's abilities> mcp:write", resource_metadata="…", error_description="…"` (RFC 6750 §3.1), with a JSON-RPC error for the request's `id` that says the same in the holder's language (`Notice::NeedsWrite`). The tool doesn't run and nothing is logged; the client signs in again, its holder consents to writing, and it calls the tool once more. Claude Code does so by itself; Codex ends the call with "Insufficient scope" and gets writing with `codex mcp login <name> --scopes …` or from the start, as it asks for the metadata's scopes. A token issued on a page keeps what it was given: one that only reads doesn't see the tools that write. The server's tokens are bound to the endpoint's URL under `APP_URL`, `resource(issuer)` of `APP_URL`, whatever host a request names, and work nowhere else; the tokens people issue themselves keep working. Without `authorized_by` nothing of this exists.

When the application is its own authorization server, as with laravel-rust-oauth 0.7 or later in the same application, name it with `.authorized_here()` instead of `authorized_by`, and give that server `laravel_rust_mcp_access::resource` and the same hosts to trust: `OAuthServiceProvider::new::<User>(laravel_rust_mcp_access::resource).trust_hosts(["*.tenants.example"])` next to `.authorized_here().trust_hosts(["*.tenants.example"])`. A request to a host the application trusts, such as a tenant's, then finds the endpoint as a resource of that host: its metadata, its challenge and the tokens it takes name that host, written as the authorization server writes its issuer (`APP_URL`'s scheme, lower case, no dot at the end, a port only when it isn't the scheme's own), and a token bound to one host works under no other. Every other host, the loopback ones included, finds `APP_URL`'s. Under a host only one of the two trusts, a client finds no token that works. Under `*`, every host a request names, the loopback ones included, is an issuer, and the endpoint a resource of its own there.

> [!WARNING]
> Name `*` only when something before the server has turned every other host away, as [laravel-rust-multi-tenant](https://crates.io/crates/laravel-rust-multi-tenant) does with a host no tenant has. Otherwise anyone who sends another `Host` has the server describe itself as that host, an attack on the `Host` header.

## Tools

A tool implements `Tool<User>`: its name (`area_action`), its area, its `Effect`, a description in the user's language, the JSON Schema of its arguments, and `call`. Derive the schema from the arguments' type, so it can't name other fields than the tool reads:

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

Check the same policy as the page's handler before reading the arguments, then read them with `arguments::<T>()`, which applies `T`'s rules as a form would (rules that need a request, such as `current_password`, don't run): a field left out gets its rule's message, such as "The enabled field is required.", and a value its rules let through but its type can't take gets `ARGUMENTS_UNREADABLE` under that field. Arguments that aren't an object, `null` included, are refused by the protocol with `-32602` before any tool is looked up, so they tell nothing about which tools there are; leave `arguments` out for none. Errors become the client's answer: `404` as "not found", `403` as a missing permission, with the refusal's reason when it gives one, such as `abort_with(403, "Only the author may change this.")` or `Access::deny(…)`, as the framework shows it to a client (without the context added on its way), and the package's own words otherwise, `429` from `laravel::rate_limit` as how long to wait, in the text and as `structuredContent.retryAfter`, `InvalidInput` as the messages by field, anything else as an internal error, which is reported and not shown.

A tool that reads answers at most 1 MiB, as JSON. A larger answer stays with the server, which logs a warning with the tool's name, and the client gets `mcp-access.too_large` in its place, which asks for less, such as with a filter or a smaller page: a model would fill its context with it. Give a tool that may list much a page or a filter. A tool that writes answers in full, since what it did is done.

The effect is what a call does: `Effect::Reads`, `Creates` (something new on every call, such as a record or a mail), `Updates` (sets something to what the arguments say) or `Deletes`. Tokens without `mcp:write` see only tools that read (unless their client may ask for writing, see [Signing in through OAuth](#signing-in-through-oauth)), every call of the others is logged, and clients learn from it whether a tool is read-only, may overwrite or remove something, and may be called twice safely (`readOnlyHint`, `destructiveHint`, `idempotentHint`), so they ask the user only when it matters. Every tool says `openWorldHint: false`: it works on the application's own data, not on an open world such as a web search.

A tool another package brings, such as an audit log's, is there only while that package is switched on: its `is_switched_on` says so, and while it says no the tool is missing from `tools/list` and a call answers as for a tool that doesn't exist. Your own tools are there by default.

`call` also gets the request the call came in, as `McpRequest`, with the API token it came with (`token()`). Its `extract::<T>()` gives what a handler would get as a parameter of type `T`, such as `Passwords<User>` to send a link.

## The log

A tool that does more than read runs in a transaction together with its entry in `mcp_actions` (`McpAction`), and a call that fails is logged after the rollback. When the database ends that transaction for a conflict with another call at the same time (a deadlock, a serialization failure, a lock it waited for in vain, a row changed since it was read on MySQL and MariaDB, or a busy database on SQLite), the server runs the call again from the start after a short pause, three times at most, and then answers `mcp-access.conflict`, which asks the client to try again; the log keeps that call as failed. So a writing tool may run more than once for one call: what it does in the database rolls back with each attempt, but what it does elsewhere, such as sending a mail or calling another service, belongs in `db::after_commit`, which runs once, after the call is done. A tool's own `db::transaction_with_attempts` runs only once inside the call's transaction: the server's attempts take its place. A conflict the database reports only after waiting, such as a lock waited for until its timeout, is waited for on each attempt, and a limit the tool counts itself outside the database counts each attempt. The entry keeps only the arguments the tool's schema declares, without secrets, after Rails' `filter_parameters` and the OWASP Logging Cheat Sheet. A field is secret by the list the Laravel for Rust packages share in `laravel-rust-support` (`is_secret_name`), whatever the case and with `-` and `.` read as `_`: when its name contains `passw`, `passphrase`, `secret`, `token`, `crypt`, `credential`, `authorization`, `bearer`, `cookie`, `certificate`, `signature`, `session`, `sessid`, `api_key`, `apikey` or `private_key`; when one of its words is `pwd`, `otp`, `totp`, `pin`, `jwt`, `salt`, `ssn`, `cvv`, `cvc`, `sid`, `dsn` or `mnemonic`; or when it ends in the word `key` or `code` (`privateKey`, `recovery_codes`), but not after a word such as `primary`, `sort`, `zip` or `status`. So is a field of the application's `secret_fields(..)`, one the tool names in `secret_arguments()` by its whole name, such as `&["iban"]`, read as the shared list reads names, and one its schema marks `writeOnly`, which `schema::<T>()` does for a field `T` skips when serializing (`#[serde(skip_serializing)]`), at any depth and behind a `$ref`. Its texts and numbers become `[removed]`, nested ones included, while `true`, `false` and `null` stay, so a switch such as `password_reset` still shows. Long texts are shortened and anything above 4 KB is replaced by its size. The package keeps entries for 365 days and deletes older ones every day at 03:41 UTC with `mcp-access:prune`, which it schedules itself, on one runner: set `.keep_log_for(90.days())` and `.prune_daily_at("02:15")` on the provider for others. `prune(before)` deletes the entries made before `before`; one made exactly then stays.

A change a person makes in the browser to a holder who works only through tokens belongs in the same log, so that it tells the whole story of that holder: `record_from_browser(&me, &holder, "service_accounts_update", arguments)` writes an entry made by `me`. Where an entry came from is its `origin()`: `Origin::Token` with the token's id and name, or `Origin::Browser` with who made it; `Origin::Unrecorded` is a change in the browser that 0.1 logged without who made it. Each is kept in columns of its own, and the table refuses an entry with both, or with only part of either, so no argument of a tool can pass for either.

## Looking after tokens

The token pages ask your application, through the `McpAdministration` you hand to `administered_by`, before they read any filter or touch any token:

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
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

- `visible` says whose tokens and entries a person may learn of: `Everyone`, everyone's `Except` holders a query selects, or `Only` some. The lists, their counts and their filters leave out everyone else.
- `Holder` is the API tokens' `Holder`, re-exported here: `<kind>:<id>`, the same in every package built on tokens.
- `describe` names the holders on a page. One it leaves out is left out of the page, and revoking its tokens, or asking for it by id, answers `404`; one it describes with `may_revoke: false` shows without the button, and revoking answers `403`. Whether they may revoke is only asked with `Asking::Revoking`: the log asks `Asking::Names` and needn't pay for it.
- `may_name_without_tokens`, `kind_label`, `made_by` and `revoked` have defaults: a filter keeps a holder's name only while it holds a token, a holder has no kind next to its name, the log shows who changed something in the browser by their name (`made_by` is asked once for every such person on a page), and nothing happens after revoking.

A holder appears in URLs and filters as `<kind>:<id>`, such as `user:5`; anything else doesn't parse, with `InvalidHolder`.

## Tokens

`issue(&user, NewToken { name, access, areas, expires_in_days })` issues an API token for MCP clients and returns it once in plain text. Prove first that whoever asks is the user, such as with their password. `access` is `Access::Read` or `Access::ReadWrite`, `areas` the areas it reaches, and without `expires_in_days` it works as long as the API tokens give a token. Its errors are `AREAS_REQUIRED` and `AREA_CLOSED` under `areas` (an area the holder may not reach or grant, or switched off), `WRITE_CLOSED` under `access`, and the API tokens' own, such as for the name or too many tokens, and `ISSUING_THROTTLED` under `name` beyond the limits of the API tokens' [`IssuingLimit`](https://docs.rs/laravel-rust-api-tokens/latest/laravel_rust_api_tokens/struct.IssuingLimit.html), which `issue` counts in a request too. `MESSAGES` lists the package's errors with a name, such as `mcp_access_area_closed`; translate them by these names, since the English text may change in a patch release. `offered_to(&user)` lists the areas a user may give a new token, `reaches(&user, &token, area)` whether a user's `ApiToken` reaches an area, `access_of` and `is_connected` tell about a token, and `ListedToken` is a token as a page shows it, with the URL that revokes it. Its `every_area` says that it was given every ability (`*`), so it reaches every area its holder may, also one added later. `ListedToken::all::<Area>(user.tokens().await?, |token| route!(destroy, token))` lists a holder's tokens and reads the clients that last used them in one query, however many there are; `last_clients_of(&tokens)` gives those clients' names by token id for a list of your own, such as a tool's. `McpRequest` keeps the token's secret and its request's headers out of its debug output.

## Events

Switching MCP on or off, or an area's state, dispatches `laravel_rust_mcp_access::events::McpSettingsChanged` with the
switches before and after, inside the transaction that stores them, and only when something changed: from the settings
page, `McpSettings::save` and the `mcp-access:enable` and `mcp-access:disable` commands alike. Listen with
`#[listener(at_dispatch)]` to act in the same transaction, such as to write an audit log entry; compare the two with
`is_enabled()` and `state(area)` for each of your areas. The event doesn't say who switched: the listener runs in the
request or command that did, and reads that from there. Tokens are API tokens: laravel-rust-api-tokens tells when they
are issued and revoked, also when the overview revokes one or all of a holder's.

## The routes

| Method | Path | With `ui` | As JSON |
| --- | --- | --- | --- |
| POST | `/mcp` | – | the endpoint, among the API routes |
| GET | `/mcp/settings` | the settings page | the switches and every area with its state |
| PUT | `/mcp/settings` | back to the page | the switches as stored |
| GET | `/mcp/tokens` | everyone's tokens | the tokens with their filters and pages |
| DELETE | `/mcp/tokens/{api_token}` | back, with a toast | 204 |
| DELETE | `/mcp/holders/{kind}/{id}/tokens` | back, with a toast | 204 |
| GET | `/mcp/actions` | the log | the entries with their filters and pages |

`routes` mounts `/mcp`, `admin_routes` the token pages and `settings_routes` the settings.

`/mcp/settings` takes `{ "enabled": true, "areas": { "notes": "read_only" } }`; an area not named is on, a name no area has is ignored. A client that asks for JSON (`Accept: application/json`) always gets JSON.

## Console

| Command | What it does |
| --- | --- |
| `laravel mcp-access:log [--limit <n>]` | Shows the latest entries of the log. |
| `laravel mcp-access:enable` / `laravel mcp-access:disable` | Switches MCP on or off. |
| `laravel mcp-access:prune` | Deletes the log's entries past the time it keeps them; scheduled daily by the package. |
| `laravel mcp-access:ui` | Writes the pages into `resources/js` (with `ui`). |

Tokens are issued, listed and revoked with the API tokens' commands, such as `laravel api-tokens:issue <user> Laptop --ability notes --ability mcp:write`. A token issued there reaches no more than its user may grant, like one issued on a page.

## Without Inertia

Leave the `ui` feature off: the endpoint and its tools don't need it, the routes of the settings and of looking after tokens answer JSON (see [The routes](#the-routes)), and the core's Rust functions serve pages of your own. A user's tokens, in a plain HTML view `resources/views/tokens/index.html`, and a new one shown once:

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
# impl laravel_rust_mcp_access::McpArea for Area { const ALL: &'static [Self] = &[Area::Notes, Area::Admin]; fn ability(self) -> laravel_rust_api_tokens::Ability { laravel_rust_api_tokens::Ability::new("notes", "Notes") } }
# #[laravel::model::model] #[derive(laravel::auth::Authenticatable)] struct User { id: i64, #[auth(username)] name: String, #[serde(skip)] password: laravel::hash::PasswordHash, #[serde(skip)] remember_token: Option<laravel::auth::RememberToken>, is_active: bool, is_admin: bool, is_guest: bool, is_super_admin: bool, admin_since: Option<laravel::time::Timestamp> }
# impl laravel_rust_api_tokens::HasApiTokens for User { type Key = i64; async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> { Ok(None) } fn token_holder_id(&self) -> i64 { self.id } async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(true) } async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) } }
# impl laravel_rust_mcp_access::McpHolder for User { type Area = Area; fn holder_name(&self) -> String { self.name.clone() } async fn may_use_mcp(&self) -> laravel::Result<bool> { Ok(true) } async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> { Ok(true) } }
# fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
# fn main() {}
```

For everyone's tokens and the log, `oversight::tokens::list` and `oversight::actions::list` take the `Visible` your `McpAdministration` answers and a filter, as the pages do.

## TypeScript

With the `typescript` feature, the types a page shows implement [ts-rs](https://crates.io/crates/ts-rs)'s `TS`. A page struct of [laravel-rust-wayfinder](https://crates.io/crates/laravel-rust-wayfinder) can then hold them, and `wayfinder:generate` writes their TypeScript next to the page's:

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

In TypeScript their names begin with `Mcp`, as the package's own pages call them, so they don't clash with types of the same name elsewhere, such as an application's `Access`:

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

Timestamps are `string`, as serde sends them; a logged call's `arguments` are any JSON, `JsonValue`. That name is ts-rs's own for `serde_json::Value`, without the `Mcp` prefix: a crate that brings it through ts-rs too declares it alike, but a type of your own called `JsonValue` clashes with it, so name yours otherwise. ts-rs is part of the public API with this feature on: a new major version of ts-rs comes with a new minor version of this crate. Without the feature nothing of it is built.

## Updating

After `cargo update`, run `laravel mcp-access:ui` with `ui`, so the pages in `resources/js` match the new version; `assert_ui_current` fails until you do. Then `laravel wayfinder:generate`, for their props.

## Upgrading from 0.9

Raise this dependency to `0.10`, and with `ui` run `laravel mcp-access:ui`, then `laravel wayfinder:generate`:

1. `McpHolder::may_reach` takes a second argument, `reach: Reach<'_>`: `Reach::Granting` when the area is given, on the token form, a consent page and the pages that list the areas, and `Reach::Through(token)` for a request that came with that token. A holder that answers alike for both ignores it (`_reach: Reach<'_>`).
2. `resource` takes the issuer, `resource(issuer: &str) -> String`, as laravel-rust-oauth 0.7 asks for it: give it to `OAuthServiceProvider::new` as it is. Code of your own that called `resource()` gives it `APP_URL`.
3. Translate `mcp-access.conflict` in each language: a writing call that keeps meeting others at the same time answers with it.
4. A tool that writes may run up to three times for one call: move what it does outside the database, such as sending a mail, into `db::after_commit`.

## Upgrading from 0.8

Raise this dependency to `0.9`, with laravel-rust-api-tokens `0.6` in the same step (see its CHANGELOG), and with `ui` run `laravel mcp-access:ui`, then `laravel wayfinder:generate`:

1. Translate `mcp-access.needs_write` in each language: a client that may only read and calls a tool that writes now reads it in its holder's language in the JSON-RPC error. `WWW-Authenticate` keeps the English, as its `error_description` allows ASCII only.
2. A `match` of your own on `Access`, `AreaState`, `Origin`, `Outcome`, `TokenStatus`, `TokenSort`, `ActionSort`, `Visible`, `Asking` or `Revoked` needs an arm for what a later version adds, such as `_ => …`. `Direction` stays as it is.
3. `SecretFields` and `ListedToken::held_by` are no longer public: give secret fields with `secret_fields(..)` on the provider, as before. `MenuItem` is laravel-rust-support's, with the same fields, but `#[non_exhaustive]`: build one with `MenuItem::new(label, href, flag)` instead of a struct literal, and give a pattern that takes it apart a `..`.
4. The resource tokens are bound to is `APP_URL`'s `/mcp`, whatever host a request names. An application whose clients reach the endpoint under another name, through `trust_hosts`, and whose authorization server bound tokens to that name: those tokens stop working, and their clients sign in again, now for `APP_URL`'s resource.
5. A refused host or origin answers with the request's `id` in its JSON-RPC error, as the `429` and the protocol's errors do, instead of `null`. The `401` that asks for a token and the `404` of a switched-off endpoint are no JSON-RPC answers and carry no `id`.

## Upgrading from 0.7

Raise this dependency to `0.8`, and with `ui` run `laravel mcp-access:ui`. Nothing in your code changes; clients see three answers change:

- With `authorized_by`, the `WWW-Authenticate` of a request without a working token no longer names `mcp:write`, so a client signs in to read. It is asked for writing with a `403` and `error="insufficient_scope"` when it calls a tool that writes, and signs in again. A client that can't, such as Codex, gets writing from the metadata, which still names it, or by asking for it. Tokens issued before keep their abilities.
- A refused host answers `403` with a JSON-RPC error instead of the text "The MCP endpoint doesn't answer for this host.", and a refused origin, which answered an empty `403`, the same.
- Without a preselected area, the challenge names no scope instead of `mcp:write` alone.

## Upgrading from 0.6

Raise this dependency to `0.7`, and with `ui` run `laravel mcp-access:ui`. The endpoint now answers only for the host in `APP_URL`, `localhost`, `127.0.0.1` and `::1`, in every environment, and refuses every other host with `403` and a warning in the log that names it. If clients reach the endpoint under another name, name it with `.trust_hosts([...])`: a subdomain of `APP_URL`'s host (which the framework's `TrustHosts` allows), a name from your `middleware.trust_hosts`, a tunnel to a developer's machine (ngrok, cloudflared), or the name behind a proxy that rewrites `Host` without forwarding the original one in `X-Forwarded-Host` from a proxy you trust. Clients now ask for the abilities of the areas marked `.preselected()` and `mcp:write` only (see [Signing in through OAuth](#signing-in-through-oauth)).

## Upgrading from 0.5

Raise this dependency to `0.6`. With `ui`, the application needs `laravel-rust-wayfinder` 0.3 with its `WayfinderServiceProvider`, as the pages read their props from `@/wayfinder/pages`: run `laravel mcp-access:ui`, then `laravel wayfinder:generate`. The components no longer declare `McpToken` and `McpActionEntry` themselves: import them from `@/wayfinder/pages`, where they now say that `every_area`, `holder_kind`, `via_browser`, `by` and a holder's `kind` always come, as the server has always sent them.

## Upgrading from 0.4

Upgrade the application to laravel-rust 0.3 first, as its `docs/upgrade.md` describes, and raise this dependency to `0.5`, with laravel-rust-api-tokens `0.5`, in the same step. If your application translates the notices, add `mcp-access.too_large` to each language.

## Upgrading from 0.3

Raise the version to `0.4`, with laravel-rust-api-tokens `0.4`. The compiler shows every place to change:

1. `HasApiTokens` needs `may_use_tokens` and `may_grant` from every holder: see the API tokens' CHANGELOG.
2. `McpAdministration` needs `may_oversee`, who opens the token pages, and `may_switch`, who switches MCP for the
   installation: the answers your guards in front of `admin_routes` and `settings_routes` gave until now. `OwnTokens`
   lets everyone signed in oversee their own tokens and nobody switch.
3. Take your guards out from in front of `admin_routes` and `settings_routes`: they bring `Authenticate` and those
   checks with them. Whoever they turn away gets `404` instead of your guard's `403`; without an administration, every
   page of theirs answers `404`.
4. Switched off, MCP is gone: the token pages answer `404` too, instead of staying open to revoke. Only the settings
   stay, as they are the switch: switch it on there, or in the console (`mcp-access:enable`).
5. `menu()` is async and returns a `Result`: `menu().await?`. It lists only the settings while MCP is off.
6. Take your schedule line for `prune` out: the package prunes its log itself, after 365 days unless
   `keep_log_for` says otherwise.

## Upgrading from 0.2

Raise this dependency to `0.3` together with laravel-rust-api-tokens `0.3`, and run `laravel migrate` for the new column of the API tokens. Mount `routes` among the API routes without a prefix (`api_prefix("")`), so the endpoint's metadata lands at `/.well-known/oauth-protected-resource/mcp`, where a client looks for it. Without `authorized_by` the endpoint answers as before, and tokens issued before keep working.

## Upgrading from 0.1

0.2 keeps no tokens of its own: MCP clients sign in with API tokens. The migration `mcp_tokens_become_api_tokens` moves every token, and the tokens your users have keep working:

1. Add `laravel-rust-api-tokens` and `schemars`, and set up the API tokens' provider before this one, with `.prefix("cm")`, `.abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>()))` and **`.accept_tokens_without_checksum()`**: the tokens of 0.1 have no checksum. Only the moved tokens may come without one, marked as issued without it; a new token cut short is still turned away. Once every client has a new token, at the latest before the moved ones expire, drop that line, and the old ones stop working. Which moved tokens are still in use, and by whom, the database tells: `SELECT holder_type, holder_id, name, last_used_at FROM api_tokens WHERE issued_without_checksum AND last_used_at > CURRENT_TIMESTAMP - INTERVAL '30 days'` (on MySQL `INTERVAL 30 DAY`).
2. Turn your `Area` constants into an enum implementing `McpArea`, with abilities of the **same names**: the moved tokens keep their areas under those names. `.opt_in()` becomes an ability without `.preselected()`, every other one gets `.preselected()`.
3. `McpHolder` loses `mcp_holder` and `mcp_holder_id`: implement `HasApiTokens` instead, with `find_token_holder` and `token_holder_id`, and `may_grant` for `mcp:write`, for every kind of holder and for an enum over them alike. `reaches(&self, &Area)` becomes `may_reach(&self, Area)`, answering what it did. `may_use_mcp` has no default any more, and `translate` takes a `Notice`; translate `mcp-access.try_again_in` too, a plural message by `count()`, and `mcp_access_write_closed`, new in `MESSAGES`.
4. `McpAccessServiceProvider::new` takes only the tools; `max_tokens_per_holder` and `max_lookups_at_once` are the API tokens' settings now.
5. Tools: `area()` returns your enum, `input_schema()` a map, best `schema::<T>()` with `T` deriving `JsonSchema`.
6. `issue` takes `NewToken { name, access, areas, expires_in_days }` and returns the API tokens' `NewAccessToken`. `Expiry`, `Issued`, `McpToken`, `tokens_of`, `has_tokens`, `revoke_all_of`, `TokenLimit`, `LookupLimit`, `TOO_MANY_TOKENS` and `NAME_INVISIBLE` are gone; their counterparts are the API tokens', such as `holder.revoke_tokens()` where an account is deleted. `USER` is `laravel_rust_api_tokens::USER`. `reaches(&holder, &token, area)` is asynchronous and asks the holder.
7. Pages: `Areas` is no longer public, so don't resolve it; `ListedToken::new::<Area>(token, revoke)` is asynchronous and finds the areas and the last client itself. `Holder::of` returns a `laravel::Result`. In `oversight`, `TokenStatus::ALL` is a slice, `tokens::list` returns a `Paginator<ApiToken>` and `tokens::destroy` takes an `ApiToken`.
8. The log: `McpAction::source` and `by` among the arguments are gone; read `origin()`. `McpAdministration::made_by` gets every person of a page at once and answers by holder. `McpSettings` has no public fields and isn't `Deserialize`: read `is_enabled()` and `state(area)`, change it with `with_enabled` and `with_state`.
9. The console commands `mcp-access:issue-token`, `mcp-access:tokens` and `mcp-access:revoke-token` are gone: use `api-tokens:issue`, `api-tokens:list` and `api-tokens:revoke`.
10. With `ui`, run `laravel mcp-access:ui`. A new token's form posts `access` (`read` or `read_write`) and `expires_in_days` instead of `read_only` and `expiry`, and the section takes `lifetimes`, the days to choose from, instead of `expiries`.

What the migration does with each token:

- Same id, same hash of its secret, same holder, name and times of use. Its areas become its abilities, and `mcp:write` is added unless it only read.
- A token that never expired works for 365 days from the migration, the longest an API token may, and the migration logs a warning with their number once it has committed; one with an expiry keeps it, an expired one stays expired, and a revoked one was deleted in 0.1 and stays gone. On PostgreSQL no new token gets the id of an old one, revoked ones included; see [Limitations](#limitations) for MySQL, MariaDB and SQLite.
- The client that used it last moves to `mcp_token_clients`.
- An MCP token whose id an API token already has can't move. It stops working, its log entries keep its name but no longer its id, and the migration logs a warning with their number. Only applications that issued API tokens before can have such tokens; their holders need new ones.
- The log keeps every entry: those made in the browser keep who made them in columns of their own, `by` leaves their arguments. A `by` from before holders had kinds names a holder of the entry's own kind, as both were users then. An entry whose arguments weren't an object kept no `by`, and stays `Origin::Unrecorded` rather than being put down to anyone.

## Limitations

- **Switches broken before their first read.** That area states were stored at all is noted by the first read through `McpSettings` (the settings page, issuing a token, any MCP request). States stored without such a read, only by `feature::all()` or by 0.1.1 and earlier, that break or are deleted before one count as never stored and open every area; so do states that are deleted while the note itself is no longer JSON. Closing this would need the framework's feature store to write a value and its note together, which it doesn't offer publicly.
- **The upgrade from 0.1 undoes itself only on PostgreSQL and SQLite.** There it runs in one transaction, and on PostgreSQL it moves the sequence beyond every id an MCP token ever had. MySQL and MariaDB commit each change of a table at once, so an upgrade that fails halfway stays halfway: one that stopped at the log's check, as up to 0.2.2, finishes when `laravel migrate` runs again, any other has to be finished by hand. On MySQL, MariaDB and SQLite a new token may get the id of a token revoked last in 0.1. That id opens nothing, as the old secret doesn't match the new token, and the log had already let go of it.
- **On MySQL and MariaDB the log's table doesn't check `token_id`.** They refuse a check on a column whose foreign key sets it to null, so there the table checks only that an entry came from a token or from the browser, not both. That `token_id` stands only with a call through a token is kept by the package, which writes the log in no other way; a row the application writes with its own SQL could carry a token's id beside an entry from the browser, and the log page would then list it under that token.
- **The tokens' limits are the API tokens'.** Throttling, lookups at once and the token limit hold as `laravel-rust-api-tokens` describes them, with its own limitations.
- **No sessions, no notifications.** The endpoint answers each request on its own; it sends nothing unasked.
- **Clients from mid-2025 on.** Protocol version 2025-03-26 isn't offered: a client that speaks only that one, such as one built on the TypeScript SDK before 1.13, gets 2025-11-25 back from `initialize` and stops there with its own message. A request after `initialize` without `MCP-Protocol-Version` gets `400` with `-32020`.
- **The switch holds `true` or `false`.** The framework counts any other value stored for `mcp-access` in the `features` table as on, and replaces one that isn't JSON with the default, on. Change the switch only through the package or `laravel::feature`, never by hand in the table.

## Developing

```sh
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-features --locked             # against the database at DATABASE_URL: postgres://, mysql://, mariadb:// or sqlite://
cargo test --no-default-features --locked      # without the pages
MCP_ACCESS_BLESS=1 cargo test --all-features --test typescript --test pages   # rewrite the TypeScript fixture and the pages' types after an intended change
cargo deny check
scripts/rust-like-ci.sh                        # CI's Rust jobs with the Rust CI pins, in Docker, with its own PostgreSQL, MySQL, MariaDB and SQLite
npm ci && npm run types:check && npm run check && npm test   # the pages, against stand-ins for shadcn/ui
```

## Starter kit

[laravel-rust-react-starter-kit](https://github.com/bastianhenneberg/laravel-rust-react-starter-kit) is a Laravel for Rust application with React and Inertia that has this package built in: personal MCP tokens limited to areas and to reading, and the overview with the log of every MCP action. Start a new app from it (Use this template on GitHub) to see the package at work, or to begin with it already set up.

## License

MIT. See `LICENSE`.
