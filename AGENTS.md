# laravel-rust-mcp-access

An open-source Laravel for Rust package: an MCP endpoint for an application: personal tokens, the application's own tools with areas and a read-only mode, a log of every writing call, and pages to look after everyone's tokens and the log. The crate is meant to be read and reused by others, so it is held to
library standards, not application standards. It follows the `laravel-rust-packages` pattern of all our packages:
a headless core, the optional `ui` feature with the pages, one switch, the same layout, CI and README as the others.

## Layout

- The crate is the repository root: `src/`, its migrations in `database/migrations/`, tests of the public API in
  `tests/` (a test application in `tests/common/mod.rs`), inner workings in the modules' own tests.
- `resources/js/pages/vendor/mcp-access/` and `resources/js/vendor/mcp-access/` — the pages and components for the `ui`
  feature, in the same place as in an application, which gets them with `laravel mcp-access:ui`. Every file is listed in
  `src/ui.rs`; a test checks the list against the folders. `toasts.ts` holds only the wording of the toasts, which an
  application loads with every page; the rest is in `i18n.ts`.
- `resources/js/tests/` — Vitest tests of the pages, against plain stand-ins for the application's shadcn/ui
  components in `resources/js/tests/shadcn/`. Not part of the crate.
- `.agents/skills/` — agent skills (see Skills below).

## Commands

- Lint: `cargo clippy --all-targets --all-features --locked -- -D warnings`, and the core alone with
  `--no-default-features`
- Test: `cargo test --all-features --locked` and `cargo test --no-default-features --locked`. The tests need
  PostgreSQL at `DATABASE_URL`, each test on its own copy of the database.
- Format: `cargo fmt --all`
- Docs: `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --features laravel-rust/database-postgres
  --locked` (the package picks no database driver; an application does)
- Package: `cargo package --locked --features laravel-rust/database-postgres` (builds the crate on its own, as
  crates.io will)
- Pages: `npm ci`, then `npm run types:check`, `npm run check` and `npm test`
- Dependencies: `cargo deny check`; `scripts/deny-like-ci.sh` runs it as CI does (needs Docker). `npm audit` for
  the checks' own npm packages.
- CI's Rust: `scripts/rust-like-ci.sh` runs the Rust and Core alone jobs with the Rust CI pins
  (`.github/rust-version`), in Docker, with a PostgreSQL of its own; a newer clippy finds more than an older one. Run
  it on a clean checkout: `cargo package` refuses uncommitted changes.
- Oldest framework: CI's `laravel-rust minimum` job lints and tests with the oldest laravel-rust `Cargo.toml` allows.

## Skills

Load the relevant skill under `.agents/skills/` (Claude Code finds them through `.claude/skills`; `skills-lock.json`
pins the ones installed with `npx skills add`):

- `writing-laravel-rust-apps` — locating the version-matched framework docs
  (`node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs`), structure and Rust style. Never guess a
  Laravel for Rust API from Laravel for PHP.
- `database-and-models`, `auth-and-authorization`, `validation-and-input`, `inertia-frontend`,
  `testing-laravel-rust-apps` — the framework parts this crate builds on.
- `rust-best-practices` — general Rust: borrowing, errors, clippy, docs.

When skills disagree, the Laravel for Rust skills win for anything the framework covers.

## Rules for the crate

- Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html) and the
  [Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines/). The public API reads like Laravel's:
  names say the effect, no boolean arguments, every public item documented.
- Lints live in `Cargo.toml` (the Pragmatic Rust Guidelines' set, plus: no `unsafe`, no
  `unwrap`/`expect`/`panic!`/`todo!` outside tests, no `#[allow]`); `lib.rs` adds `missing_docs` and
  `missing_debug_implementations`. Fix a lint rather than silencing it; when silencing is right, use
  `#[expect(.., reason = "..")]`.
- Errors are `laravel::Result`; no panics in library code, also not on input at its edges (a date, an id).
- The core knows nothing about the pages: it builds and is tested without `ui`, and everything the pages do is
  reachable as a Rust function, as JSON on the same routes and as a console command.
- The package knows nothing of an application's roles or login: who may do what, the application answers through
  the package's traits.
- The pages import nothing of an application but its shadcn/ui components at `@/components/ui`; the table is handed
  in. Colors and sizes come only from the theme's variables.
- `laravel mcp-access:ui` replaces and removes only files with its header line, and stops at files of the application's
  own and at symbolic links before it writes anything.
- Every new dependency is justified (license, maintenance, why the framework doesn't cover it) in a comment next to
  it; `cargo deny check` and `npm audit` stay green.
- No dead code, leftovers or comments that narrate the code; comments only for a non-obvious *why*.
- Every text exists in English and German.
- The endpoint keeps every MUST of the newest MCP specification (modelcontextprotocol.io/specification) for each
  version it speaks, and each is a test in `tests/protocol.rs`: Origin checked before the token; for 2026-07-28 the
  `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` headers present once and equal to the body (`-32020`), the
  version and `clientCapabilities` in `_meta` (`-32602`), `ttlMs`/`cacheScope` on `tools/list`, `resultType` on
  every result; for older versions the version header after `initialize`, one without it answered in the oldest
  version the server speaks; an unknown version `-32022` with `supported` and `requested`; a body that isn't JSON
  `-32700`. A new protocol version starts with its changelog.
- Semver: anything public (types, functions, routes, page props, component names, translation keys, the shadcn/ui
  components the pages need) changes only in a new minor version while the crate is 0.x, with a `CHANGELOG.md` entry
  that says what an application does about it.
