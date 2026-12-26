# Laravel Rust MCP Access

An MCP endpoint for [Laravel for Rust](https://github.com/laravel/rust-framework) applications, where every client signs
in with an API token and acts as the token's holder.

This is a community package. It is not made, maintained or endorsed by Laravel.

[![crates.io](https://img.shields.io/crates/v/laravel-rust-mcp-access.svg)](https://crates.io/crates/laravel-rust-mcp-access)
[![docs.rs](https://img.shields.io/docsrs/laravel-rust-mcp-access)](https://docs.rs/laravel-rust-mcp-access)
[![CI](https://github.com/bastianhenneberg/laravel-rust-mcp-access/actions/workflows/ci.yml/badge.svg)](https://github.com/bastianhenneberg/laravel-rust-mcp-access/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/crates/l/laravel-rust-mcp-access.svg)](LICENSE)

[Deutsch](README.de.md)

![The MCP log: which token changed what, with the arguments it was given](https://raw.githubusercontent.com/bastianhenneberg/laravel-rust-mcp-access/main/docs/images/mcp-log.png)

- **A token is its holder.** It reaches only the areas its owner chose, and in those only what the holder may do
  there, asked on every request: take a permission away and their tokens lose it at once.
- **Tools can reuse your pages' code.** A tool can call the same code and policy as a page of your application. Its
  arguments' schema comes from their type, and what doesn't fit is named field by field.
- **Every call that changes something is logged**, without passwords, keys and other secrets.
- **Switches** for MCP as a whole, and for each area: on, reading only or off.
- **Tokens of [`laravel-rust-api-tokens`](https://crates.io/crates/laravel-rust-api-tokens)**: hashed, with an expiry
  and limits on guessing. Agents can also sign in through
  [`laravel-rust-oauth`](https://crates.io/crates/laravel-rust-oauth) instead of copying a token.
- **Entrances for callers you check yourself**, such as the agents of a server you trust that sign each request: an
  endpoint of its own beside `/mcp`, with its own tools and limit, that never asks a client to sign in with OAuth and
  logs whom each agent acted for. A tool asks `request.called_by()` whether a token or an agent called, and the
  compiler makes it answer both; code that gets only the account, such as a `may` that keeps a super admin's powers
  from agents, asks `current_caller()`. Not `current_token()`: an agent has no token, so it looks like the browser.
- **The endpoint checks the host**, so a page on another site that points its name at the server is refused.
- **Protocol versions** 2026-07-28, 2025-11-25 and 2025-06-18, over Streamable HTTP without sessions.
- **Pages** for everyone's tokens, the log and the switches, for Inertia and React with the `ui` feature; without it,
  the same routes answer JSON.

## Quick start

Laravel for Rust 0.5 · Rust 1.99. You need a database driver, the framework's `features` table
(`laravel::feature::table!()`), which a new application doesn't have, `laravel-rust-api-tokens` 0.10, `schemars` 1, and
a user model that implements `HasApiTokens` and `McpHolder`: who may use tokens, and which areas they reach. For the
pages (`ui`) you need Inertia with React, `laravel-rust-wayfinder` 0.5 with its provider, the shadcn/ui components
`laravel mcp-access:ui` names, and a `DataTable` component of your own, handed to the pages with
`<McpAccessUi DataTable={…}>`; run `laravel mcp-access:ui` and `laravel wayfinder:generate` before migrating.

```sh
cargo add laravel-rust-mcp-access laravel-rust-api-tokens schemars
```

`Area` is your enum of areas and `tools()` your tools; the guide declares both:

```rust
use laravel_rust_api_tokens::{Abilities, ApiTokensServiceProvider};
use laravel_rust_mcp_access::McpAccessServiceProvider;

providers.add(
    ApiTokensServiceProvider::new::<User>()
        .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>())),
);
providers.add(McpAccessServiceProvider::<User>::new(tools()));

// MCP clients look for the endpoint's metadata at the root, so the api group gets no prefix of its own,
// and every other API route names `/api` itself, as below.
routing
    .api(|route| {
        laravel_rust_mcp_access::routes::<User>(route);
        route.prefix("/api").group(routes::api::routes);
    })
    .api_prefix("");
```

```sh
laravel migrate
```

The [guide on docs.rs](https://docs.rs/laravel-rust-mcp-access) sets everything up step by step: areas, holders, tools,
the log, the pages and signing in through OAuth. [UPGRADING.md](UPGRADING.md) has the steps from each earlier version.

## If Laravel for Rust ships an MCP server

Laravel for Rust 0.5 has no MCP server. A proposal that adds one,
[laravel/rust-framework#1142](https://github.com/laravel/rust-framework/pull/1142), is open; what it brings is settled
only once it is merged. If it is merged, the endpoint and the protocol can move onto the framework's server, and
what the framework doesn't bring stays here: areas, holders that tokens act for, the log and the pages. Such a move
comes in a new minor version, with the steps in the CHANGELOG.

## Status

Early and moving with Laravel for Rust (0.x). A minor version can break your code; every break is listed in the
[CHANGELOG](CHANGELOG.md) with the steps to upgrade. Security fixes go to the latest minor version: report a
vulnerability privately as described in [SECURITY.md](SECURITY.md).

## License

MIT, see [LICENSE](LICENSE).
