//! MCP for Laravel for Rust applications, where every client signs in with an API token that acts as its holder.
//!
//! This is a community package. It is not made, maintained or endorsed by Laravel.
//!
//! Early and moving with Laravel for Rust (0.x). A minor version can break your code; every break is listed in the
//! [CHANGELOG] with the steps to upgrade. Security fixes go to the latest minor version: report a vulnerability
//! privately as described in [SECURITY.md].
//!
//! [CHANGELOG]: https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/CHANGELOG.md
//! [SECURITY.md]: https://github.com/bastianhenneberg/laravel-rust-mcp-access/blob/main/SECURITY.md
//!
//! A token never does more than its holder: it reaches only the [areas](McpArea) its owner chose and still may reach
//! and grant, and among those only what the holder may do there themselves, which the application decides through
//! [`McpHolder`]. Each [`Tool`] does what a page of the application does, through the same code. The tokens are
//! those of `laravel-rust-api-tokens`, which issues, checks and limits them.
//!
//! The sections below set the package up step by step and then say what it does, in detail.
//!
#![doc = include_str!("../docs/guide.md")]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(
    missing_docs,
    missing_debug_implementations,
    clippy::clone_on_ref_ptr,
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

pub mod administration;
mod area;
mod audit;
mod commands;
mod entrance;
pub mod events;
mod host;
mod menu;
mod messages;
mod notice;
pub mod oversight;
mod resource;
mod server;
mod settings;
mod switch;
mod token;
mod tool;
#[cfg(feature = "ui")]
mod ui;

use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use laravel::auth::Authenticate;
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::middleware::{LimitBody, Timeout};
use laravel::prelude::*;
use laravel_rust_support::TrustedHosts;

use crate::audit::SecretFields;

pub use administration::{MovedSwitches, SwitchedSettings};
pub use area::{Access, McpArea, McpHolder, OfferedArea, Reach, WRITE, abilities, may_grant, offered_to};
pub use audit::{McpAction, Origin, Outcome, prune, record_from_browser};
pub use entrance::{Agent, Caller, McpEntrance};
pub use menu::{MenuItem, menu};
pub use messages::{
    AREA_CLOSED, AREAS_REQUIRED, ARGUMENT_UNKNOWN, ARGUMENTS_UNREADABLE, SETTINGS_CHANGED, WRITE_CLOSED,
};
pub use notice::Notice;
pub use oversight::actions::ListedAction;
pub use oversight::{
    Asking, Described, Holder, HolderIds, InvalidHolder, McpAdministration, OwnTokens, Revoked, Visible,
};
pub use resource::resource;
pub use settings::{AreaState, McpSettings};
pub use switch::endpoint;
pub use token::{
    CONNECTED_WITHIN_MINUTES, ListedToken, NewToken, access_of, is_connected, issue, last_clients_of, reaches,
};
pub use tool::{
    Called, CalledBy, CurrentCaller, Effect, McpRequest, SwitchedOn, Tool, ToolPanicked, Tools, arguments,
    current_caller, refuse_unknown_arguments, schema,
};
#[cfg(feature = "ui")]
pub use ui::assert_ui_current;

use crate::area::Areas;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers the package's tables, the application's [areas](McpArea) and its [tools](Tool) for holders of type
/// `U`; add it in the app's `with_providers`, next to the API tokens' provider for the same `U`.
pub struct McpAccessServiceProvider<U: McpHolder + 'static> {
    tools: Tools<U>,
    secrets: SecretFields,
    administration: oversight::Administration,
    authorization_server: resource::AuthorizationServer,
    trusted_hosts: TrustedHosts,
    log_keeping: audit::LogKeeping,
    limit: server::TokenLimit,
    entrances: Vec<entrance::Registered<U>>,
    user: PhantomData<fn() -> U>,
}

impl<U: McpHolder + 'static> McpAccessServiceProvider<U> {
    /// The provider for an application whose clients may use these tools, in the order they are listed.
    #[must_use]
    pub fn new(tools: impl IntoIterator<Item = Arc<dyn Tool<U>>>) -> Self {
        Self {
            tools: Tools::new(tools),
            secrets: SecretFields::default(),
            administration: oversight::Administration::nobody(),
            authorization_server: resource::AuthorizationServer::default(),
            trusted_hosts: TrustedHosts::default(),
            log_keeping: audit::LogKeeping::default(),
            limit: server::TokenLimit::default(),
            entrances: Vec::new(),
            user: PhantomData,
        }
    }

    /// Keeps fields whose name contains one of `names`, without regard to case, out of the MCP log, besides the
    /// passwords, keys, tokens and the like every application's log leaves out: such as `iban` for an application
    /// that keeps bank details.
    #[must_use]
    pub fn secret_fields(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.secrets = SecretFields::new(names);
        self
    }

    /// Answers through `administration` whose tokens and log entries the people behind
    /// [`admin_routes`] may see, and whose tokens they may revoke. Without it, they see none.
    #[must_use]
    pub fn administered_by(mut self, administration: impl McpAdministration) -> Self {
        self.administration = oversight::Administration::of(administration);
        self
    }

    /// Lets clients also sign in through the OAuth authorization server whose issuer is `issuer`, such as
    /// `https://example.com`, as the MCP authorization specification asks.
    ///
    /// The endpoint then publishes its metadata at `/.well-known/oauth-protected-resource/mcp` (RFC 9728), and a
    /// request without a working token is told where it is, and which scopes to ask for, in `WWW-Authenticate`. The
    /// server issues tokens of `laravel-rust-api-tokens` bound to [`resource`] of `APP_URL`, which work here and
    /// nowhere else, whatever host a request names; the tokens holders issue themselves keep working. A client signs
    /// in to read, and is asked for [`WRITE`] by a `403` with `error="insufficient_scope"` when it calls a tool that
    /// writes (RFC 6750 §3.1), where its holder may give it.
    #[must_use]
    pub fn authorized_by(mut self, issuer: impl Into<String>) -> Self {
        self.authorization_server = resource::AuthorizationServer::At(issuer.into());
        self
    }

    /// As [`authorized_by`](Self::authorized_by), with the application's own authorization server, such as
    /// laravel-rust-oauth's, which is an issuer of its own under `APP_URL` and under each host the application trusts.
    ///
    /// A request to a host trusted here through [`trust_hosts`](Self::trust_hosts) finds the endpoint as a resource of
    /// that host: its metadata, its challenge and the tokens it takes name the host, written as the authorization
    /// server writes its issuer. Every other host, the loopback ones included, finds `APP_URL`'s. Give the
    /// authorization server the same hosts to trust as this provider, and [`resource`] to bind its tokens to: under a
    /// host only one of them trusts, a client finds no token that works.
    ///
    /// Under `*`, every host a request names, the loopback ones included, is an issuer, and the endpoint a resource of
    /// its own there. Name `*` only when something before the server has turned every other host away, as
    /// laravel-rust-multi-tenant does with a host no tenant has. Otherwise anyone who sends another `Host` has the
    /// server describe itself as that host, an attack on the `Host` header.
    #[must_use]
    pub fn authorized_here(mut self) -> Self {
        self.authorization_server = resource::AuthorizationServer::Here;
        self
    }

    /// Also answers requests for one of `hosts`, written as for the framework's `trust_hosts`: a name such as
    /// `mcp.example.com`, `*.example.com` for every subdomain of `example.com`, or `*` for every host. A port is left
    /// out; a name outside ASCII is written in Punycode, as clients send it.
    ///
    /// Unless set, the endpoint answers only for the host in `APP_URL` and the loopback ones (`localhost`, `127.0.0.1`,
    /// `::1`), on any port, and refuses every other host with `403`, a JSON-RPC error without an `id`, and a warning in
    /// the log, in every environment, so
    /// that a page on another site that points its name at the server (DNS rebinding) can't reach the endpoint. Behind
    /// a proxy the framework trusts, the host it forwards counts.
    #[must_use]
    pub fn trust_hosts(mut self, hosts: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.trusted_hosts = TrustedHosts::new(hosts);
        self
    }

    /// Keep the log's entries for `age`; 365 days unless set. The package deletes older ones every day, with
    /// `mcp-access:prune`, which it schedules on one runner.
    #[must_use]
    pub fn keep_log_for(mut self, age: impl Into<laravel::time::ExactDuration>) -> Self {
        self.log_keeping.keep_for = *age.into();
        self
    }

    /// Prune the log every day at `time`, `HH:MM` in UTC; 03:41 unless set. An invalid time keeps the application
    /// from starting.
    #[must_use]
    pub fn prune_daily_at(mut self, time: impl Into<String>) -> Self {
        self.log_keeping.prune_at = time.into();
        self
    }

    /// How many requests a token's holder may send to `/mcp`, counted per holder: 50 a minute unless set, such as
    /// `Limit::per_minute(120)`. A request over it gets `429` with `Retry-After`. The
    /// [entrances](McpEntrance) count apart, each by its own [`LIMIT`](McpEntrance::LIMIT).
    #[must_use]
    pub const fn limit(mut self, limit: laravel::rate_limit::Limit) -> Self {
        self.limit = server::TokenLimit(limit);
        self
    }

    /// Opens the entrance `E` beside `/mcp`, with its own tools, for the callers it checks itself; mount its route with
    /// [`entrance_routes`].
    #[must_use]
    pub fn entrance<E: McpEntrance<Holder = U>>(mut self) -> Self {
        self.entrances.push(entrance::Registered::of::<E>());
        self
    }

    /// Whether the application's areas, tools and entrances make sense, checked when it boots: no two areas, no two
    /// tools of `/mcp` or of one entrance, and no two entrances of one name.
    fn check(&self) -> laravel::Result<()> {
        if let Some(name) = Areas::of::<U::Area>().duplicate() {
            return Err(laravel::Error::msg(format!("The MCP area `{name}` is declared twice.")));
        }
        if let Some(name) = self.tools.duplicate() {
            return Err(laravel::Error::msg(format!("The MCP tool `{name}` is declared twice.")));
        }
        for (index, entrance) in self.entrances.iter().enumerate() {
            if self.entrances[..index]
                .iter()
                .any(|earlier| earlier.name == entrance.name)
            {
                return Err(laravel::Error::msg(format!(
                    "The MCP entrance `{}` is opened twice.",
                    entrance.name
                )));
            }
            if let Some(name) = entrance.tools.duplicate() {
                return Err(laravel::Error::msg(format!(
                    "The MCP tool `{name}` is declared twice for the entrance `{}`.",
                    entrance.name
                )));
            }
        }

        Ok(())
    }

    /// The names of the tools that write, of `/mcp` and of every entrance, each once, as the log's filter offers them.
    fn writing_tools(&self) -> Vec<&'static str> {
        let mut writing: Vec<&'static str> = self.tools.writing().collect();
        for name in self.entrances.iter().flat_map(|entrance| entrance.tools.writing()) {
            if !writing.contains(&name) {
                writing.push(name);
            }
        }

        writing
    }
}

impl<U: McpHolder + 'static> std::fmt::Debug for McpAccessServiceProvider<U> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpAccessServiceProvider")
            .field("tools", &self.tools)
            .field("secrets", &self.secrets)
            .field("administration", &self.administration)
            .field("authorization_server", &self.authorization_server)
            .field("trusted_hosts", &self.trusted_hosts)
            .field("log_keeping", &self.log_keeping)
            .field("limit", &self.limit)
            .field("entrances", &self.entrances)
            .finish()
    }
}

impl<U: McpHolder + 'static> ServiceProvider for McpAccessServiceProvider<U> {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.translations(laravel::embed!("lang"));
        app.discover(env!("CARGO_CRATE_NAME"));
        app.instance(Areas::of::<U::Area>());
        app.instance(oversight::WritingTools(self.writing_tools()));
        app.instance(self.tools.clone());
        app.instance(self.limit);
        for entrance in &self.entrances {
            (entrance.register)(app, &entrance.tools);
        }
        app.instance(self.secrets.clone());
        app.instance(self.administration.clone());
        app.instance(self.authorization_server.clone());
        app.instance(self.trusted_hosts.clone());
        app.instance(self.log_keeping.clone());
        app.schedule()
            .command("mcp-access:prune")
            .daily_at(&self.log_keeping.prune_at)
            .on_one_runner();
    }

    fn boot(&self, _app: &Container) -> impl Future<Output = laravel::Result<()>> + Send {
        std::future::ready(self.check())
    }
}

/// The MCP endpoint, `POST /mcp`, for users of type `U`.
///
/// With an [authorization server](McpAccessServiceProvider::authorized_by) also its metadata at
/// `/.well-known/oauth-protected-resource/mcp`. Mount them among the application's API routes, without a prefix,
/// which keep no session and check no CSRF token: a client signs in with its token on every request.
///
/// ```no_run
/// # fn example() { laravel::Application::configure().with_routing(|routing, _| {
/// routing.api(|route| laravel_rust_mcp_access::routes::<User>(route)).api_prefix("");
/// # }); }
/// # #[derive(Clone, Copy, Debug, PartialEq, Eq)] enum Area { Notes, Admin }
/// # impl laravel_rust_mcp_access::McpArea for Area {
/// #     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
/// #     fn ability(self) -> laravel_rust_api_tokens::Ability {
/// #         laravel_rust_api_tokens::Ability::new("notes", laravel_rust_api_tokens::text!("Notes"))
/// #     }
/// # }
/// # #[laravel::model::model]
/// # #[derive(laravel::auth::Authenticatable)]
/// # struct User {
/// #     id: i64,
/// #     #[auth(username)]
/// #     name: String,
/// #     #[serde(skip)]
/// #     password: laravel::hash::PasswordHash,
/// #     #[serde(skip)]
/// #     remember_token: Option<laravel::auth::RememberToken>,
/// #     is_active: bool,
/// #     is_admin: bool,
/// #     is_guest: bool,
/// #     is_super_admin: bool,
/// #     admin_since: Option<laravel::time::Timestamp>,
/// # }
/// # impl laravel_rust_api_tokens::HasApiTokens for User {
/// #     type Key = i64;
/// #     async fn find_token_holder(_: &str, _: i64) -> laravel::Result<Option<Self>> {
/// #         Ok(None)
/// #     }
/// #     fn token_holder_id(&self) -> i64 {
/// #         self.id
/// #     }
/// #     async fn may_use_tokens(&self) -> laravel::Result<bool> {
/// #         Ok(true)
/// #     }
/// #     async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> {
/// #         Ok(true)
/// #     }
/// # }
/// # impl laravel_rust_mcp_access::McpHolder for User {
/// #     type Area = Area;
/// #     fn holder_name(&self) -> String {
/// #         self.name.clone()
/// #     }
/// #     async fn may_use_mcp(&self) -> laravel::Result<bool> {
/// #         Ok(true)
/// #     }
/// #     async fn may_reach(&self, _: Area, _: laravel_rust_mcp_access::Reach<'_>) -> laravel::Result<bool> {
/// #         Ok(true)
/// #     }
/// # }
/// # fn tools() -> Vec<std::sync::Arc<dyn laravel_rust_mcp_access::Tool<User>>> { Vec::new() }
/// # fn main() {}
/// ```
pub fn routes<U: McpHolder + 'static>(route: &mut Router) {
    route
        .post("/mcp", server::serve::<U>)
        .middleware(switch::while_switched_on())
        .middleware(LimitBody::bytes(256 * 1024));
    route
        .get(
            "/.well-known/oauth-protected-resource/mcp",
            resource::metadata::<U::Area>,
        )
        .middleware(switch::while_switched_on());
}

/// The MCP endpoint of the entrance `E` at `path`, such as `POST /agents/mcp`, for the callers it checks itself.
///
/// Mount it among the application's API routes, without a session or a CSRF token, as [`routes`]; register the
/// entrance with [`McpAccessServiceProvider::entrance`]. It answers requests for the hosts and origins `/mcp` answers
/// for, takes bodies of up to 256 KiB, and is off while MCP is [switched off](endpoint), which it tells only a caller
/// it let in. `GET` and `DELETE` get `405`: it keeps no session and sends no stream. The route's
/// [`Timeout`] is the entrance's [time limit](McpEntrance::TIME_LIMIT) and 5
/// seconds, in place of the application's: the entrance answers a request past its limit itself.
pub fn entrance_routes<E: McpEntrance>(route: &mut Router, path: &str) {
    route
        .post(path, server::serve_entrance::<E>)
        .middleware(LimitBody::bytes(256 * 1024))
        .middleware(Timeout::after(E::TIME_LIMIT + Duration::from_secs(5)));
}

/// The pages for whoever looks after MCP: everyone's tokens at `/mcp/tokens`, and the log at `/mcp/actions`.
///
/// They also revoke one token, or all of a holder's. Who may open them, what each person sees there and what they
/// may revoke, the application answers through [`McpAdministration`]: the routes bring the framework's
/// `Authenticate` and a check of [`may_oversee`](McpAdministration::may_oversee) with them, and answer `404` to
/// whoever it turns away. Without an administration they answer `404` to everyone, and so they do while MCP is
/// [switched off](endpoint).
///
/// Mount them among the application's web routes, under the prefix you choose; they answer JSON to a client that
/// asks for it, and without the `ui` feature to every client.
///
/// ```no_run
/// # laravel::Application::configure().with_routing(|routing, _| {
/// routing.web(|route| {
///     route.prefix("/administration").group(laravel_rust_mcp_access::admin_routes);
/// });
/// # });
/// ```
pub fn admin_routes(route: &mut Router) {
    route
        .middleware(switch::while_switched_on())
        .middleware(Authenticate)
        .middleware(oversight::MayOversee)
        .group(|route| {
            route.get("/mcp/tokens", oversight::tokens::index);
            route.delete("/mcp/tokens/{api_token}", oversight::tokens::destroy);
            route.delete("/mcp/holders/{kind}/{id}/tokens", oversight::tokens::revoke_all);
            route.get("/mcp/actions", oversight::actions::index);
        });
}

/// The settings page, `/mcp/settings`, which switches MCP and its areas for the whole installation.
///
/// Who may, the application answers through [`McpAdministration::may_switch`]: the routes bring the framework's
/// `Authenticate` and that check with them, and answer `404` to whoever it turns away. Without an administration they
/// answer `404` to everyone. Unlike the package's other routes they answer while MCP is [switched off](endpoint): the
/// page is the switch, and behind itself it would leave MCP off for good once someone clicked it off.
///
/// Mount it among the application's web routes, under the prefix you choose; it answers JSON to a client that asks
/// for it, and without the `ui` feature to every client.
///
/// ```no_run
/// # laravel::Application::configure().with_routing(|routing, _| {
/// routing.web(|route| {
///     route.prefix("/super-admin").group(laravel_rust_mcp_access::settings_routes);
/// });
/// # });
/// ```
pub fn settings_routes(route: &mut Router) {
    route
        .middleware(Authenticate)
        .middleware(oversight::MaySwitch)
        .group(|route| {
            route.get("/mcp/settings", administration::show);
            route.put("/mcp/settings", administration::update);
            route.patch("/mcp/settings", administration::change);
        });
}

// The README's example needs an application, so it compiles without running.
#[doc = include_str!("../docs/readme-examples.md")]
#[cfg(doctest)]
struct ReadmeExamples;
