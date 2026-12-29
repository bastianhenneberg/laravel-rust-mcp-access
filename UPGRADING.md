# Upgrading

Each step raises this package by one minor version; going further, take them one after another. The
[CHANGELOG](CHANGELOG.md) lists every change.

## From 0.15 to 0.16

This release requires `laravel-rust` 0.7. Upgrade the application to it first, as its `docs/upgrade.md` describes for
0.6 and 0.7, and raise this dependency to `0.16` in the same step, with `laravel-rust-api-tokens` at 0.11 and
`laravel-rust-oauth` at 0.13 or later if you use it. With `ui`, run `laravel mcp-access:ui`, then
`laravel wayfinder:generate`. No table and no route parameter changes.

1. A tool whose schema has variants (`oneOf` or `anyOf`), such as `schema::<T>()` of an enum, refuses a field that the
   variant sent doesn't name. Name every field it reads in its schema, also a serde `alias`, which `schemars` leaves
   out, or let a client send others with `additionalProperties: true`.
2. Don't rely on `user.token_can(…)` in what a tool calls: over MCP it is always `true`. Ask the token,
   `McpRequest::token()` or `current_caller()`, with `can`. The areas and `mcp:write` are checked as before.

## From 0.14 to 0.15

Raise this dependency to `0.15` together with `laravel-rust-api-tokens` 0.10 (see its CHANGELOG), and
`laravel-rust-oauth` to 0.12 if you use it. With `ui`, run `laravel mcp-access:ui`, then `laravel wayfinder:generate`.

1. Wrap the label of each area's ability in `text!`, which `laravel-rust-api-tokens` re-exports:
   `Ability::new("notes", text!("Notes"))` in place of `Ability::new("notes", "areas.notes")`. A label that was a key of
   a translation becomes its English text; share the translation under that text with your pages.
2. `WRITE.label()` and `OfferedArea::label` are a `Text`: `label.english()` is the string they were, and
   `lang::get!(label.english())` says it in the request's language.

## From 0.13 to 0.14

Raise this dependency to `0.14` and run `laravel migrate`: a migration adds the agent's columns to `mcp_actions`. With
`ui`, run `laravel mcp-access:ui`, then `laravel wayfinder:generate`. A package whose tools read the token, such as
laravel-rust-audit's, needs its version for 0.14.

1. `McpRequest::token` returns `Option<&ApiToken>`, `None` for a call through an entrance. A tool that asked the token
   for more, such as `request.token().can(ability)`, decides what an agent may: `request.token().is_some_and(|token|
   token.can(ability))` keeps an agent out. A tool that does something for each `match`es on `request.called_by()`:
   `CalledBy::Token(token)` or `CalledBy::Agent(agent)`. `CalledBy` is exhaustive on purpose: a new way in comes as
   a major version, and the compiler then asks every such `match` to decide for it.
2. `Reach` has a variant `Reach::Agent(&Agent)`. Answer it in `may_reach`: `false` keeps agents out of an area.
3. `Origin` has a variant `Origin::Agent { principal, session }`, and `Outcome` one `Outcome::Suggested`. A `match`
   that names every one gets an arm for them.
4. The label of `WRITE` is "Change things through MCP". Replace a translation under `mcp-access.tokens.write` by one
   under the English text; German comes with the package.
5. A client that leaves out `MCP-Protocol-Version` after `initialize` is answered in 2025-06-18, the oldest version the
   server speaks, no longer with `400`.
6. Translate `mcp-access.actions.outcomes.suggested`, `mcp-access.actions.via_agent`, `mcp-access.actions.via_agent_in`
   and `mcp-access.actions.agent` where your application words the pages itself, and `mcp-access.took_too_long` ("That
   took too long. Try again.") where `McpHolder::translate` translates the `Notice`s: `Notice::ALL` has it. The log's
   column `mcp-access.actions.columns.token` is now `mcp-access.actions.columns.through` ("Through"), and
   `mcp-access.overview.actions_hint` and `mcp-access.actions.description` name agents beside tokens: a wording of your
   own under these keys changes alike.

## From 0.12 to 0.13

Raise this dependency to `0.13` together with laravel-rust-api-tokens `0.9` (see its CHANGELOG), and laravel-rust-oauth
`0.11` if you use it. With `ui`, run `laravel mcp-access:ui`, then `laravel wayfinder:generate`.

An application that collects the menu entries of several of this author's packages in one list raises them in the same
step: `MenuItem` is one type only where they use the same `laravel-rust-support`, here 0.2.

1. `McpAdministration::revoked` is called in the transaction that revokes, and only when this request revoked something:
   `Revoked::All(0)` no longer comes. An error from it keeps the tokens working. Move what a rollback can't take back,
   such as a mail, into `db::after_commit`.
2. Translate `mcp-access.refused` in each language: a tool's `4xx` other than `403` and `404` without a reason answers
   with it.
3. A tool's `409` and any other `4xx` but `401` now reaches the client with its reason and is logged as `denied`, not
   `failed`; it is no longer reported. Check that the reasons your tools give are meant for the client.
4. `MESSAGES` is gone. Delete the translations under `validation.mcp_access_…`: German comes with the package. For
   another language or your own wording, add the English text to your `lang/<locale>.json`, which wins over the
   package's. `McpHolder::translate_errors` gets the errors in the framework's current language: a `speaking` that sets
   it with `lang::set_locale` needs nothing else for them.

## From 0.11 to 0.12

Upgrade the application to laravel-rust 0.5 first, as its `docs/upgrade.md` describes, and raise this dependency to
`0.12` together with laravel-rust-api-tokens `0.8`, with `ui` laravel-rust-wayfinder `0.5`, and laravel-rust-oauth
`0.10` if you use it. The package's API is the same. With `ui`, run `laravel mcp-access:ui`, as after every update.

## From 0.10 to 0.11

Raise this dependency to `0.11` together with laravel-rust `0.4`, laravel-rust-api-tokens `0.7`, with `ui`
laravel-rust-wayfinder `0.4`, and laravel-rust-oauth `0.8` if you use it. Your own code changes only where
laravel-rust's upgrade guide says so.

## From 0.9 to 0.10

Raise this dependency to `0.10`, and with `ui` run `laravel mcp-access:ui`, then `laravel wayfinder:generate`:

1. `McpHolder::may_reach` takes a second argument, `reach: Reach<'_>`: `Reach::Granting` when the area is given, on the
   token form, a consent page and the pages that list the areas, and `Reach::Through(token)` for a request that came
   with that token. A holder that answers alike for both ignores it (`_reach: Reach<'_>`).
2. `resource` takes the issuer, `resource(issuer: &str) -> String`, as laravel-rust-oauth 0.7 asks for it: give it to
   `OAuthServiceProvider::new` as it is. Code of your own that called `resource()` gives it `APP_URL`.
3. Translate `mcp-access.conflict` in each language: a writing call that keeps meeting others at the same time answers
   with it.
4. A tool that writes may run up to three times for one call: move what it does outside the database, such as sending a
   mail, into `db::after_commit`.

## From 0.8 to 0.9

Raise this dependency to `0.9`, with laravel-rust-api-tokens `0.6` in the same step (see its CHANGELOG), and with `ui`
run `laravel mcp-access:ui`, then `laravel wayfinder:generate`:

1. Translate `mcp-access.needs_write` in each language: a client that may only read and calls a tool that writes now
   reads it in its holder's language in the JSON-RPC error. `WWW-Authenticate` keeps the English, as its
   `error_description` allows ASCII only.
2. A `match` of your own on `Access`, `AreaState`, `Origin`, `Outcome`, `TokenStatus`, `TokenSort`, `ActionSort`,
   `Visible`, `Asking` or `Revoked` needs an arm for what a later version adds, such as `_ => …`. `Direction` stays as
   it is.
3. `SecretFields` and `ListedToken::held_by` are no longer public: give secret fields with `secret_fields(..)` on the
   provider, as before. `MenuItem` is laravel-rust-support's, with the same fields, but `#[non_exhaustive]`: build one
   with `MenuItem::new(label, href, flag)` instead of a struct literal, and give a pattern that takes it apart a `..`.
4. The resource tokens are bound to is `APP_URL`'s `/mcp`, whatever host a request names. An application whose clients
   reach the endpoint under another name, through `trust_hosts`, and whose authorization server bound tokens to that
   name: those tokens stop working, and their clients sign in again, now for `APP_URL`'s resource.
5. A refused host or origin answers with the request's `id` in its JSON-RPC error, as the `429` and the protocol's
   errors do, instead of `null`. The `401` that asks for a token and the `404` of a switched-off endpoint are no
   JSON-RPC answers and carry no `id`.

## From 0.7 to 0.8

Raise this dependency to `0.8`, and with `ui` run `laravel mcp-access:ui`. Nothing in your code changes; clients see
three answers change:

- With `authorized_by`, the `WWW-Authenticate` of a request without a working token no longer names `mcp:write`, so a
  client signs in to read. It is asked for writing with a `403` and `error="insufficient_scope"` when it calls a tool
  that writes, and signs in again. A client that can't, such as Codex, gets writing from the metadata, which still names
  it, or by asking for it. Tokens issued before keep their abilities.
- A refused host answers `403` with a JSON-RPC error instead of the text "The MCP endpoint doesn't answer for this
  host.", and a refused origin, which answered an empty `403`, the same.
- Without a preselected area, the challenge names no scope instead of `mcp:write` alone.

## From 0.6 to 0.7

Raise this dependency to `0.7`, and with `ui` run `laravel mcp-access:ui`. The endpoint now answers only for the host in
`APP_URL`, `localhost`, `127.0.0.1` and `::1`, in every environment, and refuses every other host with `403` and a
warning in the log that names it. If clients reach the endpoint under another name, name it with `.trust_hosts([...])`:
a subdomain of `APP_URL`'s host (which the framework's `TrustHosts` allows), a name from your `middleware.trust_hosts`,
a tunnel to a developer's machine (ngrok, cloudflared), or the name behind a proxy that rewrites `Host` without
forwarding the original one in `X-Forwarded-Host` from a proxy you trust. Clients now ask for the abilities of the areas
marked `.preselected()` and `mcp:write` only (see Signing in through OAuth in the
[guide](https://docs.rs/laravel-rust-mcp-access)).

## From 0.5 to 0.6

Raise this dependency to `0.6`. With `ui`, the application needs `laravel-rust-wayfinder` 0.3 with its
`WayfinderServiceProvider`, as the pages read their props from `@/wayfinder/pages`: run `laravel mcp-access:ui`, then
`laravel wayfinder:generate`. The components no longer declare `McpToken` and `McpActionEntry` themselves: import them
from `@/wayfinder/pages`, where they now say that `every_area`, `holder_kind`, `via_browser`, `by` and a holder's `kind`
always come, as the server has always sent them.

## From 0.4 to 0.5

Upgrade the application to laravel-rust 0.3 first, as its `docs/upgrade.md` describes, and raise this dependency to
`0.5`, with laravel-rust-api-tokens `0.5`, in the same step. If your application translates the notices, add
`mcp-access.too_large` to each language.

## From 0.3 to 0.4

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

## From 0.2 to 0.3

Raise this dependency to `0.3` together with laravel-rust-api-tokens `0.3`, and run `laravel migrate` for the new column
of the API tokens. Mount `routes` among the API routes without a prefix (`api_prefix("")`), so the endpoint's metadata
lands at `/.well-known/oauth-protected-resource/mcp`, where a client looks for it. Without `authorized_by` the endpoint
answers as before, and tokens issued before keep working.

## From 0.1 to 0.2

0.2 keeps no tokens of its own: MCP clients sign in with API tokens. The migration `mcp_tokens_become_api_tokens` moves
every token, and the tokens your users have keep working:

1. Add `laravel-rust-api-tokens` and `schemars`, and set up the API tokens' provider before this one, with
   `.prefix("cm")`, the prefix of the tokens of 0.1 (`cm_<id>_<secret>`),
   `.abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>()))` and
   **`.accept_tokens_without_checksum()`**: the tokens of 0.1 have no checksum. Only the moved tokens may come without
   one, marked as issued without it; a new token cut short is still turned away. Once every client has a new token, at
   the latest before the moved ones expire, drop that line, and the old ones stop working. Which moved tokens are still
   in use, and by whom, the database tells: `SELECT holder_type, holder_id, name, last_used_at FROM api_tokens WHERE
   issued_without_checksum AND last_used_at > CURRENT_TIMESTAMP - INTERVAL '30 days'` (on MySQL `INTERVAL 30 DAY`).
2. Turn your `Area` constants into an enum implementing `McpArea`, with abilities of the **same names**: the moved
   tokens keep their areas under those names. `.opt_in()` becomes an ability without `.preselected()`, every other one
   gets `.preselected()`.
3. `McpHolder` loses `mcp_holder` and `mcp_holder_id`: implement `HasApiTokens` instead, with `find_token_holder` and
   `token_holder_id`, and `may_grant` for `mcp:write`, for every kind of holder and for an enum over them alike.
   `reaches(&self, &Area)` becomes `may_reach(&self, Area)`, answering what it did. `may_use_mcp` has no default any
   more, and `translate` takes a `Notice`; translate `mcp-access.try_again_in` too, a plural message by `count()`, and
   `mcp_access_write_closed`, new in `MESSAGES`.
4. `McpAccessServiceProvider::new` takes only the tools; `max_tokens_per_holder` and `max_lookups_at_once` are the API
   tokens' settings now.
5. Tools: `area()` returns your enum, `input_schema()` a map, best `schema::<T>()` with `T` deriving `JsonSchema`.
6. `issue` takes `NewToken { name, access, areas, expires_in_days }` and returns the API tokens' `NewAccessToken`.
   `Expiry`, `Issued`, `McpToken`, `tokens_of`, `has_tokens`, `revoke_all_of`, `TokenLimit`, `LookupLimit`,
   `TOO_MANY_TOKENS` and `NAME_INVISIBLE` are gone; their counterparts are the API tokens', such as
   `holder.revoke_tokens()` where an account is deleted. `USER` is `laravel_rust_api_tokens::USER`. `reaches(&holder,
   &token, area)` is asynchronous and asks the holder.
7. Pages: `Areas` is no longer public, so don't resolve it; `ListedToken::new::<Area>(token, revoke)` is asynchronous
   and finds the areas and the last client itself. `Holder::of` returns a `laravel::Result`. In `oversight`,
   `TokenStatus::ALL` is a slice, `tokens::list` returns a `Paginator<ApiToken>` and `tokens::destroy` takes an
   `ApiToken`.
8. The log: `McpAction::source` and `by` among the arguments are gone; read `origin()`. `McpAdministration::made_by`
   gets every person of a page at once and answers by holder. `McpSettings` has no public fields and isn't
   `Deserialize`: read `is_enabled()` and `state(area)`, change it with `with_enabled` and `with_state`.
9. The console commands `mcp-access:issue-token`, `mcp-access:tokens` and `mcp-access:revoke-token` are gone: use
   `api-tokens:issue`, `api-tokens:list` and `api-tokens:revoke`.
10. With `ui`, run `laravel mcp-access:ui`. A new token's form posts `access` (`read` or `read_write`) and
    `expires_in_days` instead of `read_only` and `expiry`, and the section takes `lifetimes`, the days to choose from,
    instead of `expiries`.

What the migration does with each token:

- Same id, same hash of its secret, same holder, name and times of use. Its areas become its abilities, and `mcp:write`
  is added unless it only read.
- A token that never expired works for 365 days from the migration, the longest an API token may, and the migration logs
  a warning with their number once it has committed; one with an expiry keeps it, an expired one stays expired, and a
  revoked one was deleted in 0.1 and stays gone. On PostgreSQL no new token gets the id of an old one, revoked ones
  included; see Limitations in the [guide](https://docs.rs/laravel-rust-mcp-access) for MySQL, MariaDB and SQLite.
- The client that used it last moves to `mcp_token_clients`.
- An MCP token whose id an API token already has can't move. It stops working, its log entries keep its name but no
  longer its id, and the migration logs a warning with their number. Only applications that issued API tokens before can
  have such tokens; their holders need new ones.
- The log keeps every entry: those made in the browser keep who made them in columns of their own, `by` leaves their
  arguments. A `by` from before holders had kinds names a holder of the entry's own kind, as both were users then. An
  entry whose arguments weren't an object kept no `by`, and stays `Origin::Unrecorded` rather than being put down to
  anyone.
