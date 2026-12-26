use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use laravel::container::Registrar;
use laravel::prelude::*;
use laravel::rate_limit::Limit;

use crate::area::{Access, McpHolder};
use crate::tool::{Tool, Tools};

/// An MCP endpoint of the application's own beside `/mcp`, for callers it checks itself rather than by a token.
///
/// Such as the agents of a server the application trusts, which sign every request. Register it with
/// [`McpAccessServiceProvider::entrance`](crate::McpAccessServiceProvider::entrance) and mount its route with
/// [`entrance_routes`](crate::entrance_routes).
///
/// It speaks the protocol as `/mcp` does, offers only its own [`tools`](Self::tools) and logs every call that writes
/// as the [agent's](Agent). It never answers `401` and never sends `WWW-Authenticate`: an MCP client that gets either
/// starts to sign in with OAuth, which such a caller can't. Nor does it answer a `429` or a `5xx`, on which such a
/// client gives up the connection: a request over the entrance's [limit](Self::LIMIT), past its
/// [time limit](Self::TIME_LIMIT) or that fails gets `200` with the tool's error or a JSON-RPC error, also when the
/// failure is an error of the application's after the check, such as a `401` or `429` from
/// [`may_reach`](crate::McpHolder::may_reach).
///
/// Its checks come in this order, so that a request the application doesn't let in learns nothing but `403`:
///
/// 1. The framework refuses a body over 256 KiB with `413` before the route runs, a method other than `POST` with
///    `405`. Its method spoofing for HTML forms also reads a form's body before the route, so a request sent as
///    `application/x-www-form-urlencoded` or `multipart/form-data` may be refused there already: with `405`, `413`,
///    `400` or `408`, never let in. Have the callers send `application/json`.
/// 2. A host or an origin `/mcp` doesn't answer for gets `403`.
/// 3. [`caller`](Self::caller) checks the request, before anything reads its body: one it turns away gets `403`, also
///    when its body isn't JSON, is a batch or names a version the server doesn't speak.
/// 4. Only then the switch: while MCP is [switched off](crate::endpoint) a caller gets `404`. Then the limit, and the
///    protocol.
///
/// ```no_run
/// use std::sync::Arc;
///
/// use laravel::prelude::*;
/// use laravel::rate_limit::Limit;
/// use laravel_rust_mcp_access::{Access, Agent, Caller, McpEntrance, Tool};
///
/// struct Agents;
///
/// impl McpEntrance for Agents {
///     type Holder = User;
///
///     const NAME: &'static str = "agents";
///     const LIMIT: Limit = Limit::per_minute(120);
///
///     fn tools() -> Vec<Arc<dyn Tool<User>>> {
///         agent_tools()
///     }
///
///     async fn caller(request: &Request) -> laravel::Result<Option<Caller<User>>> {
///         // The signature over the body as it came, and who it names, as the application's contract says.
///         let Some(signed) = verified(request).await? else {
///             return Ok(None);
///         };
///         let agent = Agent::new(signed.principal).in_session(signed.session);
///
///         Ok(Some(Caller::new(signed.user, agent, Access::ReadWrite)))
///     }
///
///     fn closed(_: &User, _: Area) -> Option<String> {
///         Some("Agents may not use this area. Switch it on under Settings, Agents.".to_owned())
///     }
/// }
/// # struct Signed { user: User, principal: String, session: String }
/// # async fn verified(_: &Request) -> laravel::Result<Option<Signed>> { Ok(None) }
/// # fn agent_tools() -> Vec<Arc<dyn Tool<User>>> { Vec::new() }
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
/// # fn main() {}
/// ```
pub trait McpEntrance: Send + Sync + 'static {
    /// Who calls through it.
    type Holder: McpHolder;

    /// Its name, such as `agents`: its calls count against [`LIMIT`](Self::LIMIT) apart from those of `/mcp` and of
    /// other entrances.
    const NAME: &'static str;

    /// How many requests a caller may send, counted per [session](Agent::session) of a holder, or per holder for an
    /// agent without one: 50 a minute unless set, as at `/mcp`.
    const LIMIT: Limit = Limit::per_minute(50);

    /// How long a request may take, the arrival of its body and the check included: 25 seconds unless set, less than
    /// the 30 seconds the framework gives a request. A request past it gets `200`, a call of a tool its error asking to
    /// try again, any other request a JSON-RPC error, and one whose caller isn't known yet, such as one whose body
    /// never arrives, `403`; what it was doing stops, so a tool's change in the database rolls back. The route takes 5
    /// seconds more than this from the application's [`Timeout`](laravel::http::middleware::Timeout), whatever its own,
    /// so no `503` comes from there.
    const TIME_LIMIT: Duration = Duration::from_secs(25);

    /// Its tools, in the order clients list them, read once when the application starts: only these, none of `/mcp`
    /// unless they are among them. A tool still works only in an area its holder [reaches](McpHolder::may_reach)
    /// through the agent, and only reads unless the caller may [write](Access::ReadWrite).
    fn tools() -> Vec<Arc<dyn Tool<Self::Holder>>>;

    /// Who sends `request`, as the application checks it: with the body as it came, [`Request::content`], whatever
    /// its `Content-Type` says, and the path, [`OriginalUri`](laravel::axum::extract::OriginalUri) among its
    /// extensions. `None` turns it away with `403`. Asked for every request, before anything else reads its body, so
    /// a holder's rights count as they are now; whether they may use MCP at all is for this check to answer, as
    /// [`McpHolder::may_use_mcp`] is asked only of token holders.
    ///
    /// # Errors
    ///
    /// When the check can't be done, such as when the database can't be read: the client gets `403` too, as it isn't
    /// known whom it lets in, and an error other than `403` is reported, a panic as well.
    fn caller(request: &Request) -> impl Future<Output = laravel::Result<Option<Caller<Self::Holder>>>> + Send;

    /// What the caller reads instead of "Unknown tool" when it calls a tool of this entrance it may not use now, one
    /// of `area`: an area its holder doesn't reach through the agent or that is switched off, a tool that writes when
    /// the caller or the area only reads, or a tool [switched off](Tool::is_switched_on). The client gets it as the
    /// tool's error (`isError`), which a model reads, such as where to switch the area on. The tool stays missing from
    /// the list. `None`, as unless set, answers as for a tool that isn't there.
    fn closed(holder: &Self::Holder, area: <Self::Holder as McpHolder>::Area) -> Option<String> {
        let _ = (holder, area);
        None
    }
}

/// Who calls through an [entrance](McpEntrance), as the application checked them: the holder the agent acts as, the
/// agent, and how far it may act.
pub struct Caller<U: McpHolder> {
    pub(crate) holder: U,
    pub(crate) agent: Agent,
    pub(crate) access: Access,
}

impl<U: McpHolder> Caller<U> {
    /// `agent`, acting as `holder` within the areas the holder [reaches](McpHolder::may_reach) through it, as far as
    /// `access` lets it.
    #[must_use]
    pub const fn new(holder: U, agent: Agent, access: Access) -> Self {
        Self { holder, agent, access }
    }
}

impl<U: McpHolder> fmt::Debug for Caller<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Caller")
            .field("holder", &self.holder.holder_name())
            .field("agent", &self.agent)
            .field("access", &self.access)
            .finish()
    }
}

/// An agent that calls through an [entrance](McpEntrance): whom it acts for and in which session, as the log keeps
/// them. The limit counts only the session the check names here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    principal: String,
    session: Option<String>,
}

impl Agent {
    /// The most characters the log keeps of the principal.
    pub const LONGEST_PRINCIPAL: usize = 256;
    /// The most characters the log keeps of the session.
    pub const LONGEST_SESSION: usize = 255;

    /// An agent acting for `principal`, such as `person`, `job:42` or `channel:support`, in no session.
    #[must_use]
    pub fn new(principal: impl Into<String>) -> Self {
        Self {
            principal: principal.into(),
            session: None,
        }
    }

    /// The agent, in `session`, such as the name of a conversation: its calls count against the entrance's
    /// [limit](McpEntrance::LIMIT) per session of a holder, apart from those of its holder's other sessions and from
    /// another holder's session of the same name. Name only a session the check
    /// vouches for, such as one the caller's signature covers, never one the client chooses itself, such as
    /// `Mcp-Session-Id`: a client that names a new session each time would never reach the limit.
    #[must_use]
    pub fn in_session(mut self, session: impl Into<String>) -> Self {
        self.session = Some(session.into());
        self
    }

    /// Whom it acts for.
    #[must_use]
    pub fn principal(&self) -> &str {
        &self.principal
    }

    /// Its session, if it named one.
    #[must_use]
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }
}

/// The tools of the entrance `E`, registered by its provider.
pub(crate) struct EntranceTools<E: McpEntrance> {
    pub(crate) tools: Tools<E::Holder>,
    entrance: PhantomData<fn() -> E>,
}

impl<E: McpEntrance> EntranceTools<E> {
    pub(crate) const fn new(tools: Tools<E::Holder>) -> Self {
        Self {
            tools,
            entrance: PhantomData,
        }
    }
}

/// An entrance as its provider keeps it until the application starts: its name, its tools, and how to register them
/// under its type.
pub(crate) struct Registered<U: McpHolder> {
    pub(crate) name: &'static str,
    pub(crate) tools: Tools<U>,
    pub(crate) register: fn(&mut Registrar, &Tools<U>),
}

impl<U: McpHolder> Registered<U> {
    pub(crate) fn of<E: McpEntrance<Holder = U>>() -> Self {
        Self {
            name: E::NAME,
            tools: Tools::new(E::tools()),
            register: |app, tools| {
                app.instance(EntranceTools::<E>::new(tools.clone()));
            },
        }
    }
}

impl<U: McpHolder> fmt::Debug for Registered<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entrance")
            .field("name", &self.name)
            .field("tools", &self.tools)
            .finish_non_exhaustive()
    }
}

impl<E: McpEntrance> Clone for EntranceTools<E> {
    fn clone(&self) -> Self {
        Self {
            tools: self.tools.clone(),
            entrance: PhantomData,
        }
    }
}

impl<E: McpEntrance> fmt::Debug for EntranceTools<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EntranceTools")
            .field("entrance", &E::NAME)
            .field("tools", &self.tools)
            .finish()
    }
}
