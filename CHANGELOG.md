# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/).

## 0.16.2 – 2027-01-02

Switching MCP or an area on can ask for the password again, and the list of everyone's tokens counts only holders the
application knows.

### Upgrading

With `ui`, run `laravel mcp-access:ui`, then `laravel wayfinder:generate`, as after every update. No table changes, and
without the two answers below everything works as before.

- To have the password confirmed before anything opens, answer `confirm_opening` in your `McpAdministration` and hand
  `McpAccessUi` a `Confirmation`.
- Where your application issues API tokens to others than people and service accounts, such as devices, name the kinds
  your `describe` knows in `holder_kinds`.

### Added

- `McpAdministration::confirm_opening`: what the application answers before `PUT` or `PATCH /mcp/settings` opens
  something, such as a request for the password, so that whoever takes over an open session can't switch on what was
  closed. It is asked only when MCP is switched on or an area lets tokens do more than it did, compared with the
  switches as the last change left them. Closing never asks. The default asks for nothing.
- `McpAccessUi` takes a component `Confirmation`, which the settings page shows above the switches, and the page shows
  at the switch why a change was refused.
- `McpAdministration::holder_kinds`: the kinds of holders the application knows. The default counts every kind.
- `administration::change`, the handler behind `PATCH /mcp/settings`, and its input `MovedSwitches` are public, as
  `show` and `update` are.

### Fixed

- With `holder_kinds`, tokens of other kinds of holders, which the list leaves out, no longer count in its total or
  leave its pages empty.
- A long title, or a token's long name without a space, breaks instead of running off a phone. The name cut off the new
  token, which is shown only once, and ran out of the question before revoking.

## 0.16.1 – 2026-12-29

A settings page left open no longer switches MCP back on that someone else switched off meanwhile.

### Upgrading

With `ui`, run `laravel mcp-access:ui`, then `laravel wayfinder:generate`, as after every update: only the new page
sends single switches. A client of your own that sends `PUT /mcp/settings` with switches it read a while ago has the
same trap; let it send `PATCH` with those it moves. No table changes.

An application that lists the wording of the package's toasts itself gets one more key,
`mcp-access.settings.changed_meanwhile`.

### Security

- The settings page sends only the switch that was moved. It sent all of them as it showed them with every click, so a
  page open since before someone switched MCP or an area off switched it on again, without a question.

### Added

- `PATCH /mcp/settings` moves the switches it names and leaves the others as they are stored. With `enabled_seen` and
  `areas_seen`, the state the client showed before, a switch someone else moved to another state since is refused with
  `409` and `SETTINGS_CHANGED`, on the page with a toast, instead of overwritten. `PUT` still replaces them all.

### Fixed

- `McpSettingsChanged`, and so the entry of an audit log that listens to it, is no longer missing when the database
  ended the first attempt to store a switch for another transaction, as in a deadlock.
- The log keeps the arguments of a tool whose schema has variants, such as an enum's. The entry had none of the
  variants' fields.
- UPGRADING.md has the steps to 0.15 and 0.16, and the guide says that `laravel feature:purge` without names switches
  MCP and every area on again.

### Changed

- Whether an error is a conflict between transactions is told by `is_transaction_conflict` of `laravel-rust-support`
  0.3.1. The same errors count as before.

## 0.16.0 – 2026-12-27

The package runs on `laravel-rust` 0.7. A tool whose arguments are an enum refuses the fields it doesn't have, and two
changes of the switches at the same moment are told as what they are.

### Upgrading

This release requires `laravel-rust` 0.7. Upgrade the application to it first, as its `docs/upgrade.md` describes for
0.6 and 0.7, and raise this dependency to `0.16` in the same step, with `laravel-rust-api-tokens` at 0.11 and
`laravel-rust-oauth` at 0.13 if you use it: an application on `laravel-rust` 0.7 can't use a package built for 0.5.
With `ui`, run `laravel mcp-access:ui`, then `laravel wayfinder:generate`, as after every update.

- No table and no route parameter of this package has another name: the framework's new rules for plurals and
  singulars (its 0.6) don't touch them. Look at your own models and resource routes, as its `docs/upgrade.md` says.
- A tool whose schema has variants (`oneOf` or `anyOf`), such as `schema::<T>()` of an enum, now refuses a field that
  the variant sent doesn't name. Name every field it reads in its schema, also a serde `alias`, which `schemars`
  leaves out, or let a client send others with `additionalProperties: true`.
- Don't rely on `user.token_can(…)`, which `laravel-rust` 0.6 brought, in what a tool calls: over MCP it is always
  `true`. Ask the token, `McpRequest::token()` or `current_caller()`, with `can`. The areas and `mcp:write` are
  checked as before.
- The feature store gets one more flag, `mcp-access_changing`. It switches nothing.

### Fixed

- A field that the variant sent of an enum doesn't have gets `ARGUMENT_UNKNOWN`, as any other field a tool doesn't
  know. It was passed over in silence, so that a misspelled field reported a success.
- Switching MCP on while someone else switches it off is told as a change (`McpSettingsChanged`), on the settings page
  and with `mcp-access:enable` and `mcp-access:disable`. What was stored before was read too early, so the event could
  be missing, and a log of these events ended with "off" while MCP was on.
- `/.well-known/oauth-protected-resource/mcp` says `Vary: X-Forwarded-Host`, as the authorization server's metadata
  does: a shared cache behind a proxy could give one tenant the resource of another.

### Changed

- The rule for `trust_hosts` is `TrustedHosts` of `laravel-rust-support` 0.3, which `laravel-rust-oauth` uses, too.
  The resource differs from before only where it differed from the authorization server's issuer, so that its tokens
  didn't work: a request over `http` naming port 80 behind a proxy that ends TLS, an IPv6 address not in its shortest
  form, and a host outside ASCII.
- The wait over a limit is rounded up from the first nanosecond, as the framework's `Retry-After`.
- `MenuItem` is that of `laravel-rust-support` 0.3.

## 0.15.2 – 2026-12-26

### Fixed

- A tool refuses a field it doesn't know instead of silently passing over it, so a misspelled field no longer reports
  a change that never happened. A field of the call that no `arguments::<T>()` reads while the tool runs and its
  `input_schema` doesn't name gets `ARGUMENT_UNKNOWN` under its own name once the tool is done, where it would
  otherwise succeed: its policy and its record come first, and what a tool that writes did is rolled back. A tool that
  reads its arguments in two steps needs nothing more; one whose schema sets `additionalProperties` to anything but
  `false`, or has `patternProperties`, takes any field as before. Only the fields of the call itself are checked.
  `schema::<T>()` of a struct says `additionalProperties: false`, that of an enum leaves it to its variants. A tool of
  yours that reads a field without `arguments` must name it in its schema, and one that does what its
  transaction doesn't undo, such as writing to another database, calls the new `refuse_unknown_arguments()` before
  it does so.

## 0.15.1 – 2026-12-26

### Fixed

- On a narrow screen, the MCP log fits the page and no longer cuts off an outcome of two words, such as "Ungültige
  Eingabe" in German: the account stands above the tool, as it stands above the token's name in the list of tokens, and
  the badges of both lists take a second line where they need one. Run `laravel mcp-access:ui` to update the pages.

## 0.15.0 – 2026-12-26

The areas are the abilities of `laravel-rust-api-tokens` 0.10, whose label is a `Text`, which only `text!("…")`
makes: a key by name doesn't compile, nor does a plain string.

### Upgrading

Raise this dependency to `0.15` together with `laravel-rust-api-tokens` 0.10 (see its CHANGELOG), and
`laravel-rust-oauth` to 0.12 if you use it. With `ui`, run `laravel mcp-access:ui`, then `laravel wayfinder:generate`,
as after every update. Wrap the label of each area's ability in `text!`, which `laravel-rust-api-tokens` re-exports:

```rust,ignore
// Before
use laravel_rust_api_tokens::Ability;

fn ability(self) -> Ability {
    const NOTES: Ability = Ability::new("notes", "areas.notes").preselected();
    NOTES
}

// After
use laravel_rust_api_tokens::{Ability, text};

fn ability(self) -> Ability {
    const NOTES: Ability = Ability::new("notes", text!("Notes")).preselected();
    NOTES
}
```

A label that was a key of a translation becomes its English text; share the translation under that text with your
pages. `WRITE.label()` is a `Text` now: `lang::get!(WRITE.label().english())` says it in the request's language.

### Changed

- `WRITE` is made with `text!("Change things through MCP")`.
- `OfferedArea::label` is a `Text`, the area's label in English, where it was a `&'static str`; in Rust,
  `label.english()` is that string. The pages get the same string as before.

## 0.14.3 – 2026-12-25

### Added

- `current_caller()` and `CurrentCaller`: who is calling over MCP in the current request, the token at `/mcp` or the
  agent at an entrance, for code that gets only the account, such as the `may` of another package's holder; `None`
  outside an MCP call, such as in the browser. Keep a super admin's powers from the agents that act as them with
  `is_super_admin && !matches!(current_caller().await, Some(CurrentCaller::Agent(_)))`. A check of whether
  `current_token()` is `None` gives them to agents as well, as an agent calls without a token (guide, "Who calls, for
  code that gets only the account").

### Fixed

- On a narrow screen, the MCP log says for whom an agent acted, and in which session, as the wide screen does in the
  column that is hidden there. It only said that an agent acted. Run `laravel mcp-access:ui` to update the page.

## 0.14.2 – 2026-12-25

### Fixed

- A request at an entrance whose body never arrives gets `403` once the entrance's `TIME_LIMIT` is up, as any caller it
  doesn't know. It got the framework's `503`, and an error in the log with it, though an entrance promises never to
  answer a `5xx`. The arrival of the body now counts against the time limit.
- An entrance's `caller` sees every `Content-Type` of a request that names more than one, not only the first.
- The guide says which requests the framework refuses before an entrance's `caller` sees them: one sent as a form may
  get `405`, `413`, `400` or `408`, as the framework's method spoofing reads its body first. No such request is let in;
  have the callers send `application/json`.
- The guide's limitations said a request after `initialize` without `MCP-Protocol-Version` gets `400`. Since 0.14.0 it
  is answered in 2025-06-18, the oldest version the server speaks, as the rest of the guide says.

## 0.14.1 – 2026-12-25

### Fixed

- An entrance's `caller` sees the body as it came whatever its `Content-Type` says. A `multipart/form-data` body
  reached it as none, and so did JSON the framework couldn't parse, which turned away with `403` a caller whose
  signature held; as no signature covers the `Content-Type`, anyone on the way could do that to a valid request. A
  caller it lets in whose body isn't JSON gets the protocol's parse error, `-32700`, as at `/mcp`. `/mcp` reads a body
  as before.

## 0.14.0 – 2026-12-25

An application opens entrances of its own beside `/mcp`, for callers it checks itself, such as the agents of a server it
trusts, and sets how many requests a token makes.

### Upgrading

See [UPGRADING.md](UPGRADING.md): `McpRequest::token` may be none, `Reach` and `Origin` have a new variant, and a
migration adds the agent's columns to the log.

### Added

- `McpEntrance`, `Caller`, `Agent`, `entrance_routes` and `McpAccessServiceProvider::entrance`: an MCP endpoint of the
  application's own, such as `POST /agents/mcp`, for callers it checks itself on the request as it came, its body
  untouched, before anything reads it: whomever the check doesn't let in, or can't check, gets only `403`, whatever the
  body holds, also while MCP is switched off. It has its own tools, never answers `401` nor sends `WWW-Authenticate`,
  counts its own limit per session of a holder, and answers the tool the caller may not use now in the words of
  `McpEntrance::closed` as the tool's error instead of "Unknown tool". It answers no `429` and no `5xx`: a request over
  its limit, past its `TIME_LIMIT` (25 seconds unless set, the application's `Timeout` giving way to it) or that fails,
  a panic included, gets `200` with the tool's error or a JSON-RPC error.
- `Notice::TookTooLong` (`mcp-access.took_too_long`): what a request past an entrance's time limit reads.
- `Reach::Agent`: `may_reach` is asked for an agent at an entrance.
- `Origin::Agent` and the columns `agent_principal` and `agent_session` of `mcp_actions`: the log keeps whom an agent
  acted for and in which session, the principal to its first 256 characters, the session to its first 255. The pages
  and `mcp-access:log` show it in place of the token.
- `Outcome::Suggested` and `McpRequest::mark_as_suggested`: a tool that stores a suggestion for a person to confirm is
  logged as suggested, not done (`mcp-access.actions.outcomes.suggested`).
- `ToolPanicked`: what is reported when a tool panics.
- `McpRequest::called_by` and `CalledBy`: whether a token or an agent sent the call, as an enum a tool `match`es on,
  so the compiler asks it to answer both; `McpRequest::agent` gives the agent or none.
- `McpAccessServiceProvider::limit`: how many requests a token's holder makes at `/mcp`, 50 a minute as before unless
  set.

### Changed

- A request after `initialize` without `MCP-Protocol-Version` is answered in 2025-06-18 instead of with `400`: the
  specification has a server assume 2025-03-26 then, which this one doesn't speak, so it takes the oldest it does.
- A tool that panics, at `/mcp` too, fails as a tool that returns an error does: its change rolls back, the client reads
  `mcp-access.failed`, the panic is reported and a call that writes is logged as failed, instead of a `500` and no
  entry in the log.
- The label of `WRITE` is its English text, "Change things through MCP", translated in `lang/de.json`, instead of the
  key `mcp-access.tokens.write`, as with laravel-rust-localization 0.9 every text is its own key.
- `McpRequest::token` returns `Option<&ApiToken>`: a call through an entrance comes with no token.
- The log's column "Token" is "Through" (`mcp-access.actions.columns.through`), as it names an agent too, and the
  pages say what tokens and agents changed. On a narrow screen, where that column is hidden, a badge "Agent" beside the
  tool shows that an agent acted.

### Fixed

- The tests that send a hundred requests at once give them two minutes instead of the framework's 30 seconds: on a
  machine under heavy load, waiting for the test's one database connection took longer.

## 0.13.0 – 2026-12-24

A revocation and the application's log entry of it are stored together, and a tool that can't do what is asked tells its
client why.

### Upgrading

See [UPGRADING.md](UPGRADING.md): `McpAdministration::revoked` runs in the transaction that revokes,
`mcp-access.refused` and `MESSAGES` need a look at your translations.

### Security

- The overview revoked tokens in one transaction and called `McpAdministration::revoked` after it. When the
  application's log entry failed, the token was gone and nobody had noted it; two administrators revoking the same token
  at once left two entries; and whether the person may revoke was asked before the token was held. All of it happens in
  one transaction now, under the token's lock, and the hook is called only for tokens this request revoked. Nobody could
  revoke more than they might have a moment earlier.

### Added

- `Notice::Refused`, `mcp-access.refused`: a tool answered a `4xx` other than `403` and `404` without a reason.
- The German translation of the package's errors, `lang/de.json`, looked up by the framework.
- The token section says why it offers no new token to who may give one no area (`mcp-access.tokens.no_areas`).

### Changed

- `MenuItem` is from `laravel-rust-support` 0.2, as in this author's other packages from now on.
- Any `4xx` of a tool but `401` answers with the reason it gives, as `403` did, such as `abort_with(409, "The invoice is
  paid already.")`. It is logged as `denied` instead of `failed` and not reported. What the database says, such as of a
  missing model or a broken constraint, is never told as the reason.

### Fixed

- Saving the settings keeps what another build of the application stored for its own areas at the same moment, as during
  a rolling deployment. An area the other had closed could be open again.
- The entry of a failed call can't be written twice when the connection to the database breaks after it.
- The pages find an application's own wording, and the labels of its areas that are keys of a translation, with
  `laravel-rust-localization` 0.9 too, which shares every text by its whole key instead of by groups. Earlier versions
  work as before.

### Removed

- `MESSAGES`, the names to translate the errors under.

## 0.12.0 – 2026-12-23

The package runs on `laravel-rust` 0.5, with `laravel-rust-api-tokens` 0.8 and, for its pages,
`laravel-rust-wayfinder` 0.5.

### Upgrading

This release requires laravel-rust 0.5. Upgrade the application to laravel-rust 0.5 first, as its `docs/upgrade.md`
describes, and raise this dependency to `0.12` in the same step, with `laravel-rust-api-tokens` 0.8: an application on
laravel-rust 0.5 can't use a package built for 0.4. With `ui`, raise `laravel-rust-wayfinder` to 0.5 as well and run
`laravel mcp-access:ui`. An application that also uses `laravel-rust-oauth` raises it to 0.10. Nothing else changes in
the application.

### Changed

- `mcp-access:prune` deletes in the command itself again instead of in a task it started for that. laravel-rust 0.5
  keeps large futures off the stack in debug builds, so a scheduled run no longer overflows it.

## 0.11.3 – 2026-12-18

### Documentation

- The README is short: what the package does, a quick start, what happens when Laravel for Rust ships an MCP server, its
  status and a screenshot, with a note at the top that this is a community package, not made by Laravel. The reference
  moved to the guide on docs.rs (`docs/guide.md`, the crate documentation), whose examples compile as doctests; the
  steps for an update are in [UPGRADING.md](UPGRADING.md).
- The crate metadata links the documentation and says it is a community package.
- The quick start first names what the package needs, with Laravel for Rust 0.4 and Rust 1.99, and its steps run in
  the order shown.

### Security

- Requires `laravel-rust-api-tokens` 0.7.2 or newer, with its fix that keeps a presented token's secret out of debug
  output. This package's own lock file doesn't change an application's: an application whose `Cargo.lock` holds an older
  version runs `cargo update -p laravel-rust-api-tokens`.

## 0.11.2 – 2026-12-17

### Security

- Within a secret argument, a key its schema doesn't name as a field, such as the key of a map, is logged as
  `[removed] 1`, `[removed] 2` and so on instead of as it was sent: a map from addresses to codes kept its addresses
  in the log. A secret object without a schema of its fields counts as such a map.
- `record_from_browser` keeps its arguments as a tool call's are kept: without the fields named as secrets, by the
  shared list and the application's `secret_fields`, at any depth, long texts shortened and at most 4 KiB. It stored
  them as given.
- The warning for a tool call that kept meeting other transactions logs the kind of the database's error, its
  SQLSTATE and MySQL error number, no longer the error itself, which names the statement and with it any value a tool
  wrote into the SQL.

## 0.11.1 – 2026-12-17

### Fixed

- `mcp-access:prune` gets through when the scheduler runs it in a debug build of laravel-rust 0.4. The scheduler's own
  frames take most of the 2 MiB of a worker or test thread there, and with the pruning on top of them an application
  with more scheduled work could overflow it. The pruning now runs in a task of its own, which starts at the foot of the
  stack, with the command's context and tracing span, and the command waits for it. Release builds and the main thread
  were not affected.

### Tests

- The upgrade tests that let an MCP token of 0.1 and an API token clash under one id no longer count on two sequences
  handing out the same number, which on Postgres missed now and then: the old token is inserted with the API token's id,
  and the sequence of 0.1's tokens moves past it, only ever forward.

## 0.11.0 – 2026-12-17

### Upgrading

- Requires laravel-rust 0.4, laravel-rust-api-tokens 0.7 and, with `ui`, laravel-rust-wayfinder 0.4; laravel-rust-oauth
  0.8 goes with it. laravel-rust 0.4 closes several request and WebSocket memory amplification paths. Your code
  changes only where laravel-rust's own upgrade guide says so.

### Changed

- A tool that refuses a call with `403` tells the client its reason only when laravel-rust's `errors::public_message`
  words it alike, the reason a browser would see: the message of the error itself, without the context added on its
  way and without its causes. An application that answers a refusal's type, or a cause inside it, with a status of
  its own, gets the package's own words instead, also in debug mode, where the framework writes the error out whole.
  So does a refusal of a `#[status(403)]` type behind anyhow's context, which the package can't tell from that
  context. The package no longer looks for the error that set the status through the framework's hidden items.
- Needs rmcp 3.15 or newer, the release the lockfile already had.

### Documentation

- The examples of `abilities`, `routes` and a holder's `may_grant` show their hidden setup one item a line, within
  120 characters.
- The README shows only the code of its examples, without the lines starting with `#` that only the doctests need:
  `docs/readme-examples.md` has each example with what it needs around it, the doctests compile it, and
  `tests/readme.rs` keeps both READMEs showing the same code. The crate ships the file, so its doctests compile from
  the published crate too.

## 0.10.1 – 2026-12-16

Needs rmcp 3.13 or newer, which refuses a tool call whose `arguments` are `null`.

This is a patch release although such a call was answered before: the refusal comes from rmcp, and every user of
0.10.0 gets it with `cargo update` today. mcp-access refuses nothing more of its own; it only raises the lowest
version of a dependency, which breaks nothing under Cargo's semver rules.

### Upgrading

1. A call of `tools/call` with `"arguments": null` is answered with the protocol error `-32602` ("invalid type: null,
   expected a map"), as one with an array or a text already was, instead of the tool's messages by field. The MCP
   schema allows only an object there, or no `arguments` at all, which is still answered field by field. The same
   goes for `"inputResponses": null` ("expected a map") and `"requestState": null` ("expected a string").

### Fixed

- A call with `"arguments": null` is refused before any tool is looked up, so a tool the token may use, one it may
  not and one that doesn't exist answer alike, and no tool runs. With rmcp 3.12 it reached the tool's own rules.

## 0.10.0 – 2026-12-15

Built on laravel-rust-oauth 0.7. With the application's own authorization server, the endpoint is a resource of each
host the application trusts, such as a tenant's; a writing call that meets another at the same time runs again instead
of failing; a tool names its own secret arguments; and a refusal tells the client its reason.

### Upgrading

See [From 0.9 to 0.10](UPGRADING.md#from-09-to-010) in UPGRADING.md: `may_reach` takes a `Reach`, `resource` takes
the issuer, translate `mcp-access.conflict`, and move what a writing tool does outside the database into
`db::after_commit`.

### Added

- `authorized_here()`: the application's own authorization server, such as laravel-rust-oauth in the same application.
  Under a host trusted through `trust_hosts`, the endpoint's metadata, challenge and the tokens it takes name that
  host, written as laravel-rust-oauth 0.7 writes its issuer (`APP_URL`'s scheme, lower case, no dot at the end, a port
  only when it isn't the scheme's own); every other host finds `APP_URL`'s. `authorized_by(issuer)` keeps `APP_URL`'s
  resource under every host.
- `Reach`, which `McpHolder::may_reach` gets: `Reach::Granting` when an area is given, `Reach::Through(&token)` when a
  request uses it, so a holder can hold some tokens to less than it reaches itself.
- `Tool::secret_arguments`: the arguments a tool keeps out of the log by their whole names, such as `&["iban"]`, at
  any depth, read as the shared list reads names. A field its schema marks `writeOnly`, as `schema::<T>()` does for
  one `T` skips when serializing, stays out too, at any depth of the arguments and behind a `$ref`.
- `Notice::Conflict`, `mcp-access.conflict`: what a client reads when its writing call kept meeting others.

### Changed

- `resource` takes the issuer it is the resource of: `resource(issuer: &str) -> String`, the shape
  laravel-rust-oauth 0.7 asks for.
- A writing call that the database ends for a conflict with another at the same time (a deadlock, a serialization
  failure, a lock it waited for in vain, MySQL's and MariaDB's 1020, SQLite busy or locked) runs again from the start
  after a short pause, three times at most, and then answers `mcp-access.conflict` and is logged as failed. Before, it
  failed at once with `mcp-access.failed` and an error in the log.
- A tool's refusal (`403`) tells the client the reason the tool gave, as the framework shows the message of a `4xx`:
  the message of the error that set the status, never its causes or the context a developer added. A refusal without
  a reason of its own still answers only that it isn't allowed.
- Every `429` of the token check, the one for too many lookups from one address at once included, answers as JSON-RPC
  with the request's `id` and `Retry-After`.
- The token dialog brings its first error into view when the server refuses the form.

### Documentation

- The examples in both READMEs and in the API docs compile as doctests instead of being ignored.
- The docs name `i64` as the whole number an `id` comes back as, and link the issuing limit.

### Tests

- An application whose areas name one ability twice doesn't boot.
- Writing calls at the same time on PostgreSQL, MySQL, MariaDB and SQLite, on a database of their own.
- The endpoint and laravel-rust-oauth 0.7 name one issuer and one resource under every host.

## 0.9.1 – 2026-12-13

### Upgrading

1. With `ui`, run `laravel mcp-access:ui` after raising the version: the pages' translation changed, and
   `assert_ui_current` fails until the application's copy is the new one.

### Fixed

- A refused host or origin and a `429` send back the request's `id` only when it is text or a whole number within
  `i64`, as the session does; any other `id`, such as an object, an array or a number with a fraction, is answered
  with `null`.
  Until now it came back as sent.
- The pages take English for a language they have no texts in, whatever the locale is called. A locale named like a
  property every JavaScript object has, such as `constructor`, broke the page.

## 0.9.0 – 2026-12-13

Built on laravel-rust-api-tokens 0.6. The request to sign in again with writing reaches a client in its holder's
language, a refused host or origin answers with the request's `id` as the `429` and the protocol's errors do, and the
resource tokens are bound to no longer follows the host a request names.

### Upgrading

See [From 0.8 to 0.9](UPGRADING.md#from-08-to-09) in UPGRADING.md: raise to `0.9` with laravel-rust-api-tokens
`0.6`, translate `mcp-access.needs_write`, give a `match` on the package's enums an arm for later variants, and sign
clients in again whose tokens were bound to another host than `APP_URL`'s.

### Added

- `Notice::NeedsWrite`, `mcp-access.needs_write`: what a client that may only read reads in the JSON-RPC error when it
  calls a tool that writes, in its holder's language through `McpHolder::translate`.

### Changed

- Requires laravel-rust-api-tokens 0.6 and laravel-rust-support 0.1.2.
- A refused host or origin answers with the request's `id` in its JSON-RPC error, when its body can be read, as the
  endpoint's other errors do; the status and the log stay as they were.
- The public enums are `#[non_exhaustive]`, except `Direction`, which has its two directions for good.
- `SecretFields` and `ListedToken::held_by`, which only the package itself uses, are no longer public.
- `MenuItem` is laravel-rust-support's, with the same fields but `#[non_exhaustive]`: build one with
  `MenuItem::new(label, href, flag)`. The package's messages are declared with its `messages!`.
- A misdeclared area or tool stops the boot with an error whose text only the log and the console show. A client of a
  router that boots at its first request got the text as the message of its `500` even without debug mode.
- The pages' dialog that asks before revoking is an `alertdialog` for assistive technology. The language of a locale
  such as `pt_BR` is found, a placeholder such as `:count` no longer replaces the start of `:counter` and only the
  placeholders given are replaced, and a copy the browser refuses no longer says it copied.

### Security

- The resource tokens are bound to (RFC 8707), and the metadata's `resource` and `resource_metadata`, are `APP_URL`'s
  `/mcp`, whatever host a request names. Before, they followed the request's host: for an application that trusts
  more than one host, a token bound to one name was refused under the other, and which resource counted was chosen by
  the request.

### Documentation

- The README names laravel-rust-localization 0.4 or 0.5 and laravel-rust-wayfinder 0.3.2, and has the step from 0.2
  to 0.3.

## 0.8.1 – 2026-12-12

### Changed

- Only `tools/list` and `tools/call` ask a holder whether they may grant `mcp:write`, which costs an application a
  query; `ping` and `initialize` no longer do.

### Fixed

- The English hint for a token's name is in US spelling, as every other text of the package: “recognize”.

### Documentation

- The README says that tokens without `mcp:write` see the tools that write when their client may ask for writing.

## 0.8.0 – 2026-12-12

A client signs in to read and asks for writing when a tool needs it. A minor release, as clients see three answers
change.

### Upgrading

1. Raise this dependency to `0.8`, and with `ui` run `laravel mcp-access:ui`. Nothing in the application's code
   changes.
2. With `authorized_by`, clients that sign in from now on start without `mcp:write`. Claude Code asks for it by itself
   when it calls a tool that writes; Codex ends such a call with "Insufficient scope" unless it asked for the
   metadata's scopes, which still name `mcp:write`, or signs in again with `--scopes`. Tokens issued before keep
   their abilities.

### Security

- With `authorized_by`, the `WWW-Authenticate` of a request without a working token names the areas marked
  `.preselected()` to read them, no longer `mcp:write`, as the MCP authorization specification asks for the least a
  client needs. A token bound to the endpoint without `mcp:write` lists the tools that write in an area that is fully
  on, where its holder may grant `mcp:write`, and calling one answers `403` with `WWW-Authenticate: Bearer
  error="insufficient_scope", scope="… mcp:write", resource_metadata="…", error_description="…"` (RFC 6750 §3.1) and
  a JSON-RPC error for the request's `id`, without running the tool. The client signs in again, its holder consents
  to writing, and it calls the tool once more (MCP authorization, step-up). A token issued on a page keeps what it was
  given. The protected resource metadata still names `mcp:write` among the scopes a client may ask for at once.

### Changed

- A refused host or origin answers `403` with a JSON-RPC error without an `id`,
  `{"jsonrpc":"2.0","id":null,"error":{"code":-32000,"message":"…"}}`, as MCP's transport allows for a refused origin
  and the MCP SDKs answer a refused host. A refused host answered with text before, a refused origin with an empty
  body.
- Without an area marked `.preselected()`, the challenge names no scope; it named `mcp:write` alone.
- A request refused for a host that can't be read, such as `Host` sent twice or one that isn't a name, is logged as
  unreadable instead of with an empty host. The README says so.

## 0.7.0 – 2026-12-12

The endpoint answers only for the application's own hosts. A minor release, as an endpoint reached under another name
answers `403` after the update until the application names that host.

### Upgrading

1. Raise this dependency to `0.7`, and with `ui` run `laravel mcp-access:ui`.
2. If clients reach the endpoint under a name other than the host in `APP_URL` and the loopback ones, name it with
   `McpAccessServiceProvider::trust_hosts`: a subdomain of `APP_URL`'s host, which the framework's `TrustHosts`
   allows, a name from `middleware.trust_hosts`, a tunnel to a developer's machine, or the name behind a proxy that
   rewrites `Host` without forwarding the original one from a proxy the framework trusts. A refused request is logged
   as a warning with its host.

### Security

- The endpoint answers only for the host in `APP_URL`, `localhost`, `127.0.0.1` and `::1`, on any port, and refuses
  every other host with `403`, in every environment and before anyone signs in. A page on another site that points
  its name at the server (DNS rebinding) sends that site's name as `Host` and as `Origin`; the check of the origin let
  it through, as it compared the origin with a URL built from the request's own host. The endpoint reads the host
  where the framework does, the one a trusted proxy forwards or else `Host`, but never falls back to another one: a
  `Host` sent twice, or with user info in it, names none.

### Added

- `McpAccessServiceProvider::trust_hosts`, for an application the endpoint is reached at under more names, written
  as for the framework's `trust_hosts`: `mcp.example.com`, `*.example.org` for its subdomains, or `*` for every host.

### Changed

- `WWW-Authenticate` and the protected resource metadata name the scopes a client asks for to begin with: the
  abilities of the areas marked `.preselected()` and `mcp:write`, as the MCP authorization specification asks for
  the least a client needs. Until now they named every area's ability, so every client asked for all of them, an
  administration's among them. A client that asks for another area still gets it, where its holder may give it.

## 0.6.1 – 2026-12-11

### Fixed

- Saving the settings page keeps the state stored for an area the application doesn't declare, such as one of a
  module a build leaves out. It dropped it before, so a later build with the area read it as on and opened what had
  been switched off.

## 0.6.0 – 2026-12-10

The pages' props are typed in Rust: laravel-rust-wayfinder writes their TypeScript into the application, and the pages
read it from there instead of declaring it themselves.

### Upgrading

1. Raise this dependency to `0.6`.
2. With `ui`, the application needs `laravel-rust-wayfinder` 0.3 with its `WayfinderServiceProvider`: the pages import
   their props from `@/wayfinder/pages`. Run `laravel mcp-access:ui`, then `laravel wayfinder:generate`.
3. The components no longer declare `McpToken` and `McpActionEntry`: import them from `@/wayfinder/pages`. There
   `every_area`, `holder_kind`, `via_browser`, `by` and a holder's `kind` are no longer optional, as the server has
   always sent them.

### Changed

- The pages for tokens, the log and the settings derive laravel-rust-wayfinder's `Page`, so `wayfinder:generate` knows
  their props, also the types of their filters (`McpTokenQuery`, `McpActionQuery`, `McpChoice`, `McpHolderKey`,
  `McpPages`) and the settings' areas (`McpSwitchedArea`). The JSON the routes send is the same.
- `ui` brings `typescript` and `laravel-rust-wayfinder` 0.3 along.
- `ListedToken` and `ListedAction` document more of their fields, which their TypeScript carries over.

## 0.5.0 – 2026-12-09

The package runs on laravel-rust 0.3, whose own database drivers replace sqlx.

### Upgrading

1. Upgrade the application to laravel-rust 0.3 first, as its `docs/upgrade.md` describes, and raise this dependency
   to `0.5` in the same step: the earlier releases of this package need laravel-rust 0.2.
2. Its migrations take the framework's renamed `Transaction` and run unchanged, under the names they had, so
   `laravel migrate` runs none of them again.
3. If the application translates the notices (`translate`), add `mcp-access.too_large` to each language.
4. With `ui`, run `laravel mcp-access:ui` after raising the version: `assert_ui_current` fails until the pages carry
   the new version.

### Added

- A tool that reads answers at most 1 MiB, as JSON. A larger answer is left out with a warning in the log, and the
  client gets `Notice::TooLarge` (`mcp-access.too_large`), which asks for less, such as with a filter or a smaller
  page. A tool that writes still answers in full.

### Changed

- Requires laravel-rust 0.3 and laravel-rust-api-tokens 0.5, the release of the tokens for it.
- `Holder` and `InvalidHolder` are the API tokens' types, which moved there unchanged, re-exported here under the same
  names: a holder from either package is the same type now. A kind written with a `:` in a revoking URL answers
  `404`, as no kind holds one.
- Which fields of a tool's arguments are secrets comes from `laravel-rust-support`, the list the audit log, the
  monitor and the developer tools share. It keeps out everything the own list did, and more: `signature`, `session`,
  `sessid`, `api_key` and `private_key` anywhere in a name, so `session_count`, `api_key_id`, `idempotency_key` and
  `private_key_pem` are now `[removed]` too. `secret_fields(..)` reads `-` and `.` in a name as `_`, as the list does.
- `laravel mcp-access:ui` and `assert_ui_current` come from the same crate, with the same messages. Where they
  differ: a file the command can't write, read or remove is an error line and exit code 1, as a missing component
  is, instead of failing the command; a file where the command needs a folder is named as in the way, instead of
  failing with "Not a directory"; a package folder that can't be read fails `assert_ui_current`, where it was passed
  over; a page reached through a symbolic link counts as outdated, as the command won't write through it.

### Semver

A minor release: the framework's types are part of the public API, and they are those of laravel-rust 0.3, and
`Holder` is now laravel-rust-api-tokens' type. Every function of the package and its signature stay.

## 0.4.3 – 2026-12-09

### Documentation

- The README says under Limitations that the switch holds `true` or `false`: the framework counts any other
  value stored for `mcp-access` in the `features` table as on. Change it only through the package or `laravel::feature`.

## 0.4.2 – 2026-12-09

### Fixed

- A `holder` or `tool` filter of the token list and the log with a control character, such as a NUL, is left out like
  any other filter that doesn't parse. Before, it reached the database, which refuses a NUL, and the page ended in an
  internal error.

### Changed

- A holder's kind is neither empty nor holds a control character: `":1"` and `"us\0er:1"` no longer parse as a
  `Holder`, and `DELETE /mcp/holders/{kind}/{id}/tokens` answers `404` for such a kind before your
  `McpAdministration` is asked about it.

### Added

- `ActionFilter::tool()`: the tool a filter names, none when its name holds a control character, as `holder()` is for
  the holder. `list` filters by it.

## 0.4.1 – 2026-12-08

### Fixed

- A dialog taller than the window, such as making a token on a low window or a phone held sideways, scrolls its
  fields and keeps its buttons in sight. Before, the button that makes the token lay outside the window and was
  reachable only with Enter. Run `laravel mcp-access:ui` again after updating.

## 0.4.0 – 2026-12-08

The token pages and the settings bring their guard with them. An application that mounted `settings_routes` without
one let everyone signed in switch MCP for the whole installation; now it can't mount them without saying who may.

### Upgrading

1. Raise the dependency to `0.4` together with laravel-rust-api-tokens `0.4`, whose `HasApiTokens` needs
   `may_use_tokens` and `may_grant` from every holder.
2. Write `may_oversee` and `may_switch` in your `McpAdministration`, with the answers your guards gave until now:

   ```rust,ignore
   impl McpAdministration for Administration {
       type Admin = User;

       async fn may_oversee(&self, admin: &User) -> laravel::Result<bool> {
           admin.has_permission(&MANAGE_MCP).await
       }

       async fn may_switch(&self, admin: &User) -> laravel::Result<bool> {
           Ok(admin.is_super_admin)
       }

       // visible, describe... as before
   }
   ```

3. Take your guards out from in front of the routes:

   ```rust,ignore
   // before
   route.prefix("/admin").middleware(RequirePermission::<User>::new(MANAGE_MCP)).group(laravel_rust_mcp_access::admin_routes);
   route.prefix("/super-admin").middleware(ensure_super_admin).group(laravel_rust_mcp_access::settings_routes);
   // now
   route.prefix("/admin").group(laravel_rust_mcp_access::admin_routes);
   route.prefix("/super-admin").group(laravel_rust_mcp_access::settings_routes);
   ```

4. Call `menu().await?` where you called `menu()`.
5. Take your scheduled task for `prune` out: the package prunes its log itself. Set `.keep_log_for(...)` and
   `.prune_daily_at("HH:MM")` on the provider where 365 days and 03:41 UTC don't suit you.

### Added

- `mcp-access:prune`, which deletes the log's entries past the time it keeps them. The provider schedules it daily on
  one runner, at 03:41 UTC after 365 days unless `prune_daily_at` and `keep_log_for` say otherwise.
- `Tool::is_switched_on`, for a tool another package brings: while it says no, the tool is missing from `tools/list`
  and a call answers as for a tool that doesn't exist. There by default.

### Changed

- **Switched off, MCP is gone.** The token pages answer `404` too, where they stayed open to revoke tokens; `menu()`
  lists only the settings, and `record_from_browser` writes nothing. Tokens, the log and the areas stay, and are all
  there again once MCP is on. Only the settings stay, as they are the switch: switch MCP on there, or with
  `mcp-access:enable`.
- `menu()` is async and returns a `Result`, as it reads the switch.

- `McpAdministration` has two more methods without a default: `may_oversee`, asked before every route of
  `admin_routes` reads its input, and `may_switch`, asked before `settings_routes` does. `OwnTokens` answers yes to
  overseeing one's own tokens and no to switching.
- `admin_routes` and `settings_routes` mount the framework's `Authenticate` and those checks: a guest is sent to the
  login page, and whoever they turn away gets `404`. Without an administration, every one of their routes answers
  `404`; until 0.3 the token pages showed nothing and the settings answered everyone.
- Requires laravel-rust-api-tokens 0.4.

### Semver

A minor release: `McpAdministration` has new required methods, the pages answer `404` where an application's guard
answered `403` and while MCP is off, `menu()` is async, and laravel-rust-api-tokens, whose types this package's public API uses, moves to 0.4.

## 0.3.0 – 2026-12-07

Clients can sign in to the endpoint through an OAuth authorization server, as the MCP authorization specification asks,
next to the tokens people issue themselves.

### Upgrading

1. Raise the dependency to `0.3` together with laravel-rust-api-tokens `0.3`, and run `laravel migrate` for its new
   column. Packages that depend on both, such as an authentication or audit package, move with them.
2. Without `authorized_by`, the endpoint answers as before: no metadata route, and the same `401` without a pointer to a
   server. Tokens issued before have no resource and keep working.
3. Mount `routes` among the API routes without a prefix (`api_prefix("")`), so the metadata lands at
   `/.well-known/oauth-protected-resource/mcp`, where a client looks for it.

### Added

- `McpAccessServiceProvider::authorized_by(issuer)`: names the authorization server. The endpoint then publishes its
  metadata at `/.well-known/oauth-protected-resource/mcp` (RFC 9728) with the server, its scopes and the header it
  takes, and tells a request without a working token where to get one in `WWW-Authenticate` (RFC 9728 §5.1).
- `resource()`: the endpoint as a resource (RFC 8707), the URL a client names when it asks for a token.
- `may_grant(holder, ability)`: answers `HasApiTokens::may_grant` for the areas by `McpHolder::may_reach`, so whatever
  offers abilities, such as an authorization server's consent page, offers only the areas the holder reaches. Before,
  every application had to write that `match` itself, and one that didn't saw areas offered its people can't use.

### Changed

- The endpoint checks tokens with `authenticate_for` of laravel-rust-api-tokens 0.3: tokens bound to it work there,
  tokens bound to another resource don't, and unbound tokens work as before.
- Requires laravel-rust-api-tokens 0.3.

### Semver

A minor release, because laravel-rust-api-tokens, whose types this package's public API uses, moves to 0.3.

## 0.2.4 – 2026-12-06

What is switched for MCP is told as an event, for an audit log or anything else that needs to know.

### Added

- `events::McpSettingsChanged` with the switches before and after, dispatched inside the transaction that stores them
  and only when something changed: from the settings page, `McpSettings::save` and the commands `mcp-access:enable` and
  `mcp-access:disable`. A listener with `#[listener(at_dispatch)]` acts in that transaction: an error it returns undoes
  the change.

### Changed

- `McpSettings::save` and the two commands read the switches before they store them, to tell whether anything changed;
  the commands now switch in a transaction.
- "Revoke all" on the overview goes through `revoke_tokens_held_by` of laravel-rust-api-tokens instead of a query of
  its own: the tokens are read under a lock and `TokensRevoked` names them, as for a single token revoked there through
  `ApiToken::revoke`. An application's listeners of that event now hear of both.
- Requires laravel-rust-api-tokens 0.2.3 or later, which brings `revoke_tokens_held_by` and the events.

### Semver

A patch release: the module and its event are new, the event `#[non_exhaustive]`; no signature changed.

## 0.2.3 – 2026-12-06

The upgrade from 0.1 runs on MySQL and MariaDB, and finishes where 0.2.2 left it halfway.

### Fixed

- The migration `mcp_tokens_become_api_tokens` runs on MySQL and MariaDB. Both refuse a check on a column whose
  foreign key sets it to null, and the log's check `mcp_actions_origin_check` named `token_id`: every application on
  MySQL or MariaDB stopped there. On those two the check now leaves `token_id` out, as the package writes it only
  together with `token_name`; on PostgreSQL and SQLite it is the same check as before, and nothing changes where the
  migration ran. The migration stays the one file it was rather than a new one, because applications that already ran
  it must not run it again, and on MySQL and MariaDB it never got through.
- On MySQL and MariaDB, run `laravel migrate` again after the upgrade stopped at that check: they commit each change of
  a table at once, so that run left everything before the check done and the migration unrecorded. The migration
  notices this and adds only the check. The warnings that run would have logged, of tokens that never expired or
  couldn't move, are not logged again.
- On MySQL and MariaDB the migration drops the log's index `mcp_actions_user_id_created_at_index`. When the migration
  `mcp_holders` dropped `user_id`, they kept the index as one on `created_at` alone, beside the one the log already
  has, where PostgreSQL and SQLite dropped it.

### Changed

- Tested on PostgreSQL, MySQL 8.4, MariaDB 11.8 and SQLite: CI runs the tests on all four, and so does
  `scripts/rust-like-ci.sh`. The upgrade's tests run on MySQL and MariaDB too, each on a database of its own, as these
  commit the test's transaction with every change of a table.

## 0.2.2 – 2026-12-05

The TypeScript of what the pages show comes from the same types serde sends, for an application that types its pages
with laravel-rust-wayfinder.

### Added

- The `typescript` feature, off by default: `ListedToken`, `ListedAction`, `OfferedArea`, `Access`, `Outcome`,
  `AreaState`, `oversight::Direction`, `oversight::tokens::TokenStatus` and `TokenSort` and
  `oversight::actions::ActionSort` implement `ts_rs::TS` (ts-rs 12, with `serde-json-impl` for a logged call's
  arguments). In TypeScript their names begin with `Mcp`, such as `McpToken` and `McpActionEntry`; timestamps are
  `string`.

### Fixed

- The log's page shows arguments that are no object, which `record_from_browser` takes as any JSON, as their JSON;
  before, it listed an array's items or a text's letters one by one. Run `laravel mcp-access:ui` to update the page.

### Semver

A patch release: the feature is new and off by default, the derives sit behind it, and without it the crate builds as
0.2.1 did; `cargo semver-checks` against 0.2.1 finds nothing, with and without the feature. With the feature on, ts-rs is
public API, so a new major version of ts-rs will come with a new minor version of this crate.

## 0.2.1 – 2026-12-05

### Added

- `ListedToken::all::<A>(tokens, revoke)` lists many tokens and reads the clients that last used them in one query, where `ListedToken::new` reads one per token; `revoke` gives each token's URL.
- `last_clients_of(&tokens)`: the names of the clients that last used `tokens`, by token id, in one query, for a list of the application's own, such as a tool's.
- `ListedToken` has `every_area`, true for a token given every ability (`*`); the token lists show it as "All" (`mcp-access.tokens.every_area`, de "Alle").

### Fixed

- A token given every ability, such as one issued on the console with `api-tokens:issue`, showed an empty "Areas" column although it reaches every area its holder may.

## 0.2.0 – 2026-12-05

MCP clients sign in with API tokens of `laravel-rust-api-tokens` now; the package keeps no tokens of its own. [UPGRADING.md](UPGRADING.md#from-01-to-02) lists every step.

### Changed

- **Breaking:** tokens are API tokens. Issuing, storing, checking, the checksum, the expiry, the token limit and the limits on guessing (30 failures a minute and 100 lookups at once per address, as before) are the API tokens'. A token's areas are its abilities, and changing things is the ability `mcp:write`; a token reaches an area while its holder may still reach the area and grant its ability, both asked on every request.
- **Breaking:** areas are an enum of the application implementing `McpArea`, each an API token `Ability`; `Area::new` and `opt_in` are gone. `McpHolder` builds on `HasApiTokens` and names the enum as `Area`; `mcp_holder` and `mcp_holder_id` are gone, `reaches(&self, &Area)` is `may_reach(&self, Area)` and, like `may_use_mcp`, has no default, so that the application decides who reaches each area even though `may_grant` grants everything by default.
- **Breaking:** `OfferedArea` has the fields `name`, `label` and `preselected` of its own instead of `area: Area`; its JSON stays the same.
- **Breaking:** `NewToken` takes `access: Access` and `expires_in_days` instead of `read_only` and `expiry`, and `issue` returns the API tokens' `NewAccessToken`. `Expiry`, `Issued`, `McpToken`, `tokens_of`, `has_tokens`, `revoke_all_of`, `TokenLimit`, `LookupLimit`, `TOO_MANY_TOKENS`, `NAME_INVISIBLE` and `USER` are gone (`holder.revoke_tokens()` replaces `revoke_all_of`), and so are `max_tokens_per_holder` and `max_lookups_at_once` on the provider, whose `new` takes only the tools.
- **Breaking:** `Tool::input_schema` returns a JSON object; `schema::<T>()` derives it from the arguments' type with `schemars`.
- **Breaking:** where a log entry came from is `McpAction::origin()`, an `Origin`: a token with its id and name, or a person in the browser, each in columns of their own. `source` and `by` among the arguments are gone, and the table refuses an entry with both, or with only part of either. `Origin::Unrecorded` is a change in the browser that 0.1 logged without who made it.
- **Breaking:** `McpHolder::translate` takes a `Notice`, the package's texts as an enum, instead of a key and its English.
- **Breaking:** `McpSettings` has private fields and no `Deserialize`: `is_enabled`, `state` and `closes_area` read it, `with_enabled` and `with_state` change it.
- **Breaking:** `Holder`'s `FromStr` fails with `InvalidHolder`, `Holder::of` returns a `laravel::Result`, and `McpAdministration::made_by` is asked once for every person of a log page.
- **Breaking:** `Areas` is no longer public; `ListedToken::new::<A>(token, revoke)` is asynchronous and finds the areas and the last client itself. `reaches(&holder, &token, area)` is asynchronous and asks the holder. In `oversight`, `TokenStatus::ALL` is a slice, `tokens::list` returns a `Paginator<ApiToken>` and `tokens::destroy` takes an `ApiToken`.
- **Breaking:** the console's `mcp-access:issue-token`, `mcp-access:tokens` and `mcp-access:revoke-token` are gone; the API tokens' commands issue, list and revoke.
- **Breaking:** the pages' new token form posts `access` and `expires_in_days`, and `McpTokensSection` takes `lifetimes` instead of `expiries`. A token always has an expiry.
- A missing token is answered with `WWW-Authenticate: Bearer`, a wrong one with `Bearer error="invalid_token"` (RFC 6750), instead of `Bearer realm="mcp"`.
- A request over a limit gets, besides `429` and `Retry-After`, a JSON-RPC error with code `-32000`, the time to wait in its message and as `data.retryAfter`; a tool that hits `laravel::rate_limit` answers with the time to wait in its text and as `structuredContent.retryAfter`. `Notice::TryAgainIn { seconds }` (`mcp-access.try_again_in`) is new, a plural message translated by `Notice::count()` as `:count`; `Notice::TooManyAttempts` stays for a `429` that doesn't say how long.
- The client that last used a token is kept in `mcp_token_clients` and noted at most once a minute, or at once when the client introduces itself with `initialize`.

### Added

- The migration `mcp_tokens_become_api_tokens`: every token of 0.1 keeps working as the API token with the same id and hash, marked as issued without a checksum, so that with `accept_tokens_without_checksum` it and no other token may come without one; its areas are its abilities; one that never expired works for 365 days from the migration, counted in a warning in the log once the migration has committed. A token whose id an API token already has can't move and is counted in the log, too. On PostgreSQL no new token gets the id of an old one, revoked ones included; the upgrade is made for PostgreSQL, see the guide's limitations for MySQL and SQLite. Entries made in the browser keep who made them, and one that kept no one stays without.
- `McpHolder::may_reach`, `WRITE`, `abilities::<A>()`, `Access`, `offered_to`, `reaches`, `access_of`, `is_connected`, `WRITE_CLOSED` (`mcp_access_write_closed` in `MESSAGES`), `Notice`, `Origin`, `InvalidHolder`, `schema`.
- The application doesn't boot with two areas or two tools of one name.

### Fixed

- Arguments that miss a field or have one of the wrong type are named field by field, such as "The enabled field is required.", instead of only "The value doesn't fit the tool's schema." for all of them.
- The warning that the areas' switches "were stored once, but can't be read now" is only logged when they were; a request that lost the race to store the first states no longer logs it.
- The log page asks who made changes in the browser once per page, not once per entry.
- `McpSettings::save` stores the switch for MCP and the areas' states in one transaction: a failure between them no longer leaves MCP switched on or off with the areas of before.

## 0.1.3 – 2026-12-05

### Fixed

- The first requests that read the areas' switches at the same moment on a fresh installation no longer get every area off, or a `500` from `feature::all()` with "The MCP areas' switches were stored once, but can't be read now". `mcp-access_areas_stored` is now set only once the states are stored, not before: a request reading them at the same moment took the note for states that were gone. It is set by the first read through `McpSettings` (the settings page, issuing a token, any MCP request); states stored by `feature::all()` alone, and broken or deleted before such a read, count as never stored and open every area, as they did for states an earlier version stored.
- `feature::all()`, and so the application's shared features, no longer fails on states that were stored once but aren't JSON or are gone. The store now replaces them with `"unreadable"`, which keeps every area off with a warning in the log until the settings are saved, just as the MCP endpoint and the settings page did before. States stored as anything but a map or switched off as a flag stay as they are, as before.

## 0.1.2 – 2026-12-05

### Added

- `NAME_INVISIBLE` in `MESSAGES` as `mcp_access_name_invisible`.
- `McpAccessServiceProvider::max_lookups_at_once` and `LookupLimit`: how many tokens from one address are looked up at once, 100 unless set.

### Security

- Failed tokens sent at once no longer pass the limit of 30 a minute per address. At most 100 tokens from one address are now looked up at once; more at the same moment get `429`, working ones too. A working token gives its place back when its lookup ends and a failed one keeps it, so a burst of guesses stops after about 100 lookups, and once 30 have failed nothing more is looked up. Clients that send in parallel from one address, such as agents or integrations behind a NAT or a company proxy, get in up to 100 at once and should stay below that, or raise it with `max_lookups_at_once`. When more arrive at once than the cache can hand out places for, those left without one, or whose failure can't be counted for the same reason, get `429` with `Retry-After: 1`, not an error. This uses the framework's `laravel-rust-cache` directly, for its `Bucket` that gives a place back, with the same requirement as `laravel-rust`, so it is the framework's own copy (see Limitations in the guide). Every failure counts, so guesses that slip in a few at a time are held to 30 a minute too, and after a burst an address waits about two seconds for each failure over the limit.
- A request with more than one `Authorization` header gets `401`: which one counted was the first, while a proxy in between may have read another.
- The log names who made a change in the browser only for entries made there (`record_from_browser`). A tool with an argument `by`, called through a token, could put any name there.
- `issue` checks the token's name as the pages show it: trimmed, not empty, at most 255 characters, without control or format characters, without any character Unicode marks as default ignorable, such as the combining grapheme joiner (U+034F), variation selectors (U+FE0F) or the Hangul fillers, and without line or paragraph separators (U+2028, U+2029) or the blank braille pattern (U+2800) (`NAME_INVISIBLE`): such a name could hide in it, turn it around on the administrator's page, or look empty or like another one. Zero-width joiners and non-joiners stay allowed, as emoji and some scripts need them. A name with an emoji that carries U+FE0F, such as ❤️, is refused, too. The console's `mcp-access:issue-token` took any name.
- The token limit holds when tokens are issued at the same moment: counting and creating run in one transaction under a lock on the holder's tokens. Before, ten requests at once took a holder from 19 tokens to 21.
- An area's switch that can't be read keeps the area off and logs a warning, and states that aren't a map, are switched off as a flag, aren't JSON or were deleted keep every area off, without replacing the stored value. Before, any unreadable state opened every area and the stored value was replaced. A second flag, `mcp-access_areas_stored`, notes that states were stored, also those an earlier version stored, from the first time they are read, as only a fresh installation opens every area. The MCP endpoint answers such states with every area off, too, not with an error.

## 0.1.1 – 2026-12-05

### Added

- `MESSAGES`, every error of the package with a name to translate it under, such as `mcp_access_area_closed`, so that an application no longer recognises them by their English text.

### Security

- `Issued` no longer shows the plain token in its debug output, and `McpRequest` no longer shows its headers, whose `Authorization` carries the token: a `{:?}` or `tracing::debug!(?request)` in a tool wrote it into the log. Neither shows the hash of the token's secret either; `McpToken`'s own debug output still does, as its type is part of the model's public API (the hash opens nothing).

## 0.1.0 – 2026-12-04

First release. The package grew inside an application and moved into a repository of its own.

### Added

- `POST /mcp`, an MCP endpoint over Streamable HTTP without sessions, for protocol versions 2026-07-28, 2025-11-25 and 2025-06-18, with `tools/list` and `tools/call`, each request checked by the rules of its version: the headers that mirror the body, the client's capabilities in `_meta`, the version in a header after `initialize`, and JSON-RPC's own errors for a body that isn't JSON. A browser may call it only from the application's own pages: another origin, one sent twice or one in other than visible ASCII gets `403`. Clients that speak only 2025-03-26 aren't served. Results of 2026-07-28 name the application as the server and keep the tool list private to the token.
- `Effect`, what a tool does (reads, creates, updates or deletes), which decides who sees it, whether it is logged, and what clients are told in `readOnlyHint`, `destructiveHint` and `idempotentHint`; every tool says `openWorldHint: false`.
- Personal tokens that act as their holder: limited to areas, optionally read-only, with an expiry, stored as SHA-256 hashes, at most 20 working ones per holder by default.
- `McpHolder` for the application's users and any other kind of holder, `Tool` for the application's tools, `Area` for what a token may reach.
- A log of every call that changes something, written in the same transaction, without secrets; `prune` to delete old entries, `record_from_browser` for changes made in the browser.
- One switch for the installation, the feature flag `mcp-access` (`endpoint`), with `mcp-access:enable` and `mcp-access:disable`; apart from it, `McpSettings` keeps each area on, reading only or off, under the flag `mcp-access_areas`.
- `admin_routes`, everyone's tokens at `/mcp/tokens` and the log at `/mcp/actions`, filtered, sorted and paged by the server, with revoking one token or all of a holder's. Whom each person sees and may revoke, the application answers through `McpAdministration`, handed in with `administered_by`; `OwnTokens` answers for applications whose only holders are their users. Without an answer, the pages show nothing.
- `settings_routes`, the settings at `/mcp/settings`.
- Every page answers JSON, and with the `ui` feature an Inertia page, written into the application with `laravel mcp-access:ui`, which replaces only files it wrote itself, and checked with `assert_ui_current`. The wording of the toasts is in `vendor/mcp-access/toasts.ts` of its own, to load with every page. The pages and components use the application's shadcn/ui components and its table, handed in with `McpAccessUi`, which also draws their filters.
- Console commands: `mcp-access:issue-token`, `mcp-access:tokens`, `mcp-access:revoke-token`, `mcp-access:log`, `mcp-access:enable` and `mcp-access:disable`.
- `menu()`, the package's pages as data for the application's menu.
