use std::fmt;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::lang;
use laravel::validation::{InvalidInput, Validate};
use laravel_rust_api_tokens::ApiToken;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::area::McpHolder;
use crate::audit::Outcome;
use crate::entrance::Agent;
use crate::messages::ARGUMENTS_UNREADABLE;

/// What [`Tool::call`] returns: the tool's result as JSON, which the client gets as text and as structured content.
pub type Called<'a> = Pin<Box<dyn Future<Output = laravel::Result<Value>> + Send + 'a>>;

/// What [`Tool::is_switched_on`] returns.
pub type SwitchedOn<'a> = Pin<Box<dyn Future<Output = laravel::Result<bool>> + Send + 'a>>;

/// Something an MCP client may do as its user, such as listing users.
///
/// Each tool belongs to one of the application's [areas](crate::McpArea); a token sees it only while it reaches that
/// area, and, for a tool whose [effect](Tool::effect) is more than reading, the token may [write](crate::WRITE).
///
/// A tool does what the matching page does, through the same code: it checks the same policy as the handler
/// **before** it reads its [`arguments`], so that errors don't tell a stranger that a hidden record exists.
///
/// An error from [`call`](Tool::call) becomes the client's answer: [`InvalidInput`] as the messages by field, any other
/// `4xx` but `401` as a refusal with the reason it gives (`abort_with(409, …)`, `Access::deny(…)`), but not the context
/// added on its way nor what the database says. Without a reason, `404` reads as "not found", `403` as a missing
/// permission and the others as something that can't be done. Anything else is an internal error, which is reported and
/// not shown.
pub trait Tool<U: McpHolder>: Send + Sync + 'static {
    /// Its name, `area_action`, such as `users_list`.
    fn name(&self) -> &'static str;

    /// The area it belongs to.
    fn area(&self) -> U::Area;

    /// What a call does. Tokens that may only read see only tools that [read](Effect::Reads), every call of the others
    /// is logged, and clients learn from it whether to ask the user first.
    fn effect(&self) -> Effect;

    /// What it does, for the client and its model, in the user's language.
    fn description(&self, user: &U) -> String;

    /// The JSON Schema of its arguments: an object, with `required` naming the fields it needs. Take it from the type
    /// the tool reads its arguments as, with [`schema`]; a field marked `writeOnly` there, as one the type skips when
    /// serializing (`#[serde(skip_serializing)]`), stays out of the log, at any depth and behind a `$ref`.
    fn input_schema(&self) -> Map<String, Value>;

    /// The names of its arguments whose values stay out of the log of the calls that write, besides those of
    /// passwords, keys, tokens and the like that every tool leaves out and the application's
    /// [`secret_fields`](crate::McpAccessServiceProvider::secret_fields): such as `iban` of a tool that changes bank
    /// details. Whole names, at any depth of the arguments, in any case and with `-` and `.` read as `_`, as the shared
    /// list reads names; none unless the tool says.
    fn secret_arguments(&self) -> &'static [&'static str] {
        &[]
    }

    /// Does it as `user`, with the request the call came in.
    ///
    /// A tool that writes may run more than once for one call: when the database ends the call's transaction for a
    /// conflict with another call at the same time, the server rolls it back and runs it again after a short pause,
    /// three times at most. What it does in the database rolls back with each attempt; what it does elsewhere, such as
    /// sending a mail, belongs in [`db::after_commit`](laravel::db::after_commit), which runs once, after the call is
    /// done. Its own [`db::transaction_with_attempts`](laravel::db::transaction_with_attempts) runs only once inside
    /// the call's transaction.
    fn call<'a>(&'a self, user: &'a U, arguments: Value, request: &'a McpRequest) -> Called<'a>;

    /// Whether it is there right now, such as while the package that brings it is switched on. Asked once a request;
    /// while it says no, the tool is missing from the list and a call answers as for a tool that doesn't exist, or at
    /// an [entrance](crate::McpEntrance) as its [`closed`](crate::McpEntrance::closed) says. There by default: this is
    /// no right, which [`McpHolder::may_reach`] and the token's abilities answer.
    fn is_switched_on(&self) -> SwitchedOn<'_> {
        Box::pin(std::future::ready(Ok(true)))
    }
}

/// What a [`Tool`] does when called, which clients read as its `readOnlyHint`, `destructiveHint` and
/// `idempotentHint`. Every tool says `openWorldHint: false`: it works on the application's own data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Effect {
    /// Only reads, such as listing users.
    Reads,
    /// Makes something new on every call, such as a record or a mail: calling it twice makes two.
    Creates,
    /// Sets something to what the arguments say, such as a user's name: calling it again changes nothing more.
    Updates,
    /// Removes something, such as a role: calling it again finds nothing left to remove.
    Deletes,
}

impl Effect {
    pub(crate) const fn writes(self) -> bool {
        !matches!(self, Self::Reads)
    }

    /// Whether it may overwrite or remove what was there, rather than only add to it.
    pub(crate) const fn is_destructive(self) -> bool {
        matches!(self, Self::Updates | Self::Deletes)
    }

    /// Whether calling it twice with the same arguments does no more than calling it once.
    pub(crate) const fn is_idempotent(self) -> bool {
        !matches!(self, Self::Creates)
    }
}

/// The HTTP request an MCP call came in, and who sent it: a client with its token, or a caller the application checked
/// itself at one of its [entrances](crate::McpEntrance).
///
/// A tool takes from it what a handler would take as an extractor, such as the password broker to send a link, and asks
/// the token what it may do beyond its own area, such as an opt-in area the tool's checks depend on.
///
/// Its debug output shows the method, the path and who called, but no header, since `Authorization` carries the token
/// itself.
pub struct McpRequest {
    parts: Parts,
    by: Sender,
    suggested: AtomicBool,
}

/// What is reported when an MCP tool panics.
///
/// The call fails as a tool's error does: its change rolls back, and a call that writes is logged as failed. A reporter
/// that tells tools' panics apart looks for it.
#[derive(Debug)]
pub struct ToolPanicked {
    /// The tool's name, such as `notes_add`.
    pub tool: String,
    /// What it panicked with, if it was text.
    pub message: String,
}

impl fmt::Display for ToolPanicked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the MCP tool `{}` panicked: {}", self.tool, self.message)
    }
}

impl std::error::Error for ToolPanicked {}

/// Who sent an MCP request, as the request keeps it.
enum Sender {
    Token(ApiToken),
    Agent(Agent),
}

/// Who sent an MCP request, as [`McpRequest::called_by`] names it: a client with its token at `/mcp`, or an agent the
/// application checked itself at one of its [entrances](crate::McpEntrance).
///
/// A tool that does something different for each `match`es on it, and the compiler asks it to answer every caller.
/// So a new way in, a new variant, is a breaking change: each application decides for it before it builds again. It
/// has no `can`: what an agent may do its [`Access`](crate::Access) says, not a token's abilities.
#[derive(Clone, Copy, Debug)]
pub enum CalledBy<'a> {
    /// A client with this token, with the abilities its holder may still grant.
    Token(&'a ApiToken),
    /// An agent through one of the application's entrances.
    Agent(&'a Agent),
}

/// Who is calling over MCP right now, as [`current_caller`] names it: a client with its token at `/mcp`, or an agent
/// through one of the application's [entrances](crate::McpEntrance).
///
/// It is [`CalledBy`] for code that gets no [`McpRequest`], such as a holder's own check of what they may do, and owns
/// what it names. Like [`CalledBy`], a new way in, a new variant, is a breaking change.
#[derive(Clone, Debug)]
pub enum CurrentCaller {
    /// A client with this token, with the abilities its holder may still grant.
    Token(ApiToken),
    /// An agent through one of the application's entrances.
    Agent(Agent),
}

/// Who is calling over MCP in the current request, for code deep in a call that gets only the account, such as the
/// `may` of a package's holder; `None` outside an MCP call, such as for a page in the browser.
///
/// It is known from the moment the request's caller is: in the holder's [`may_use_mcp`](McpHolder::may_use_mcp) and
/// [`may_reach`](McpHolder::may_reach), in the tools and all they call, also in a task spawned with
/// `laravel::task::spawn`, until the answer. It is `None` before, in an entrance's
/// [`caller`](crate::McpEntrance::caller) and the token's lookup, and in a job a tool dispatches, also with
/// `dispatch_sync`, which runs in a context of its own: check what the caller may do before dispatching it.
///
/// Keep a person's powers from the agents that act as them by asking for the agent, such as a super admin's powers,
/// which hold in the browser and for their tokens:
///
/// ```
/// use laravel_rust_mcp_access::{CurrentCaller, current_caller};
/// # struct User { is_super_admin: bool }
///
/// impl User {
///     async fn has_super_powers(&self) -> bool {
///         self.is_super_admin && !matches!(current_caller().await, Some(CurrentCaller::Agent(_)))
///     }
/// }
/// ```
///
/// Not by asking for the token: an agent calls without one, so `laravel_rust_api_tokens::current_token()` is `None` for
/// it, as in the browser, and `current_token().await.is_none_or(..)` gives the agent the super admin's powers.
///
/// # Panics
///
/// Outside the application, such as in a task spawned with `tokio::spawn`, as `laravel::once` does.
pub async fn current_caller() -> Option<CurrentCaller> {
    calling().await.get().cloned()
}

/// Names the caller of the current request for [`current_caller`], once it is known; the first one named stays.
pub(crate) async fn begin_call(caller: CurrentCaller) {
    calling().await.get_or_init(|| caller);
}

/// The caller of the current request, kept with the request alone, as every `once` value is: two requests at the same
/// time keep theirs apart, and a request that panics or runs out of time leaves nothing behind for the next one.
#[laravel::once]
async fn calling() -> Arc<OnceLock<CurrentCaller>> {
    Arc::default()
}

impl McpRequest {
    pub(crate) const fn through_token(parts: Parts, token: ApiToken) -> Self {
        Self {
            parts,
            by: Sender::Token(token),
            suggested: AtomicBool::new(false),
        }
    }

    pub(crate) const fn from_agent(parts: Parts, agent: Agent) -> Self {
        Self {
            parts,
            by: Sender::Agent(agent),
            suggested: AtomicBool::new(false),
        }
    }

    /// Who sent the call: a client with its token, or an agent through one of the application's
    /// [entrances](crate::McpEntrance).
    ///
    /// ```
    /// # use laravel_rust_mcp_access::{CalledBy, McpRequest};
    /// fn on_behalf_of(request: &McpRequest) -> String {
    ///     match request.called_by() {
    ///         CalledBy::Token(token) => format!("token {}", token.name),
    ///         CalledBy::Agent(agent) => format!("agent for {}", agent.principal()),
    ///     }
    /// }
    /// ```
    #[must_use]
    pub const fn called_by(&self) -> CalledBy<'_> {
        match &self.by {
            Sender::Token(token) => CalledBy::Token(token),
            Sender::Agent(agent) => CalledBy::Agent(agent),
        }
    }

    /// The token the call came with, with the abilities its holder may still grant; none for a call through one of the
    /// application's [entrances](crate::McpEntrance).
    #[must_use]
    pub const fn token(&self) -> Option<&ApiToken> {
        match self.called_by() {
            CalledBy::Token(token) => Some(token),
            CalledBy::Agent(_) => None,
        }
    }

    /// The agent the call came from, through one of the application's [entrances](crate::McpEntrance); none for a call
    /// with a token.
    #[must_use]
    pub const fn agent(&self) -> Option<&Agent> {
        match self.called_by() {
            CalledBy::Token(_) => None,
            CalledBy::Agent(agent) => Some(agent),
        }
    }

    /// Logs this call as [suggested](Outcome::Suggested) rather than done when it succeeds: the tool stored a
    /// suggestion for a person to confirm instead of doing what was asked, such as for an agent working on an order.
    pub fn mark_as_suggested(&self) {
        self.suggested.store(true, Ordering::Relaxed);
    }

    /// Forgets [`mark_as_suggested`](Self::mark_as_suggested) before an attempt of the call, as the one before was
    /// rolled back.
    pub(crate) fn forget_suggested(&self) {
        self.suggested.store(false, Ordering::Relaxed);
    }

    /// How the call is logged when it does what was asked.
    pub(crate) fn outcome_when_done(&self) -> Outcome {
        if self.suggested.load(Ordering::Relaxed) {
            Outcome::Suggested
        } else {
            Outcome::Done
        }
    }

    /// `T`, as a handler with a `T` parameter would get it.
    ///
    /// # Errors
    ///
    /// `T`'s rejection, such as when a service it needs isn't registered.
    pub async fn extract<T>(&self) -> laravel::Result<T>
    where
        T: FromRequestParts<(), Rejection: Into<laravel::Error>>,
    {
        T::from_request_parts(&mut self.parts.clone(), &())
            .await
            .map_err(Into::into)
    }
}

impl fmt::Debug for McpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("McpRequest");
        debug
            .field("method", &self.parts.method)
            .field("path", &self.parts.uri.path());
        match &self.by {
            Sender::Token(token) => debug.field("token", &token.id),
            Sender::Agent(agent) => debug.field("agent", agent),
        };
        debug.finish_non_exhaustive()
    }
}

/// The tools of an application, in the order clients list them.
pub struct Tools<U: McpHolder> {
    tools: Vec<Arc<dyn Tool<U>>>,
}

impl<U: McpHolder> Tools<U> {
    /// The tools, in this order.
    #[must_use]
    pub fn new(tools: impl IntoIterator<Item = Arc<dyn Tool<U>>>) -> Self {
        Self {
            tools: tools.into_iter().collect(),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Arc<dyn Tool<U>>> {
        self.tools.iter()
    }

    /// The names of the tools that write, as the log's filter offers them.
    pub(crate) fn writing(&self) -> impl Iterator<Item = &'static str> {
        self.tools
            .iter()
            .filter(|tool| tool.effect().writes())
            .map(|tool| tool.name())
    }

    /// The first name two tools share, if any.
    pub(crate) fn duplicate(&self) -> Option<&'static str> {
        self.tools
            .iter()
            .enumerate()
            .find(|(index, tool)| self.tools[..*index].iter().any(|earlier| earlier.name() == tool.name()))
            .map(|(_, tool)| tool.name())
    }
}

impl<U: McpHolder> Clone for Tools<U> {
    fn clone(&self) -> Self {
        Self {
            tools: self.tools.clone(),
        }
    }
}

impl<U: McpHolder> fmt::Debug for Tools<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.tools.iter().map(|tool| tool.name()))
            .finish()
    }
}

/// A tool's arguments as `T`, checked field by field by `T`'s rules, as a form would be: a missing field gets the
/// message of its `required` rule under its own name, not one for the whole call.
///
/// Rules that need a request don't run here, such as `authorize`, `current_password` or one that reads the route:
/// check those in the code both the handler and the tool call.
///
/// # Errors
///
/// [`InvalidInput`] when the arguments break `T`'s rules, or, with [`ARGUMENTS_UNREADABLE`] under the field, don't
/// fit its type.
pub async fn arguments<T: DeserializeOwned + Validate + Sync>(arguments: Value) -> laravel::Result<T> {
    let arguments = match arguments {
        Value::Null => Map::new(),
        Value::Object(fields) => fields,
        _ => {
            return Err(InvalidInput::new()
                .with("arguments", lang::get!(ARGUMENTS_UNREADABLE))
                .into());
        }
    };
    T::declared_rules().validate(&arguments).await?;

    let input: T = serde_path_to_error::deserialize(Value::Object(arguments)).map_err(|error| {
        let path = error.path().to_string();
        let field = if path == "." { "arguments".to_owned() } else { path };
        InvalidInput::new().with(field, lang::get!(ARGUMENTS_UNREADABLE))
    })?;

    Ok(input)
}

/// The JSON Schema of `T` as a tool's [`input_schema`](Tool::input_schema), derived with `schemars`:
///
/// ```no_run
/// # use laravel::validation::Validate;
/// # use schemars::JsonSchema;
/// # use serde::Deserialize;
/// # use serde_json::{Map, Value};
/// #[derive(Deserialize, Validate, JsonSchema)]
/// struct NewNote {
///     #[validate(required, max_length(255))]
///     body: String,
/// }
///
/// # struct AddNote;
/// # impl AddNote {
/// fn input_schema(&self) -> Map<String, Value> {
///     laravel_rust_mcp_access::schema::<NewNote>()
/// }
/// # }
/// ```
#[must_use]
pub fn schema<T: JsonSchema>() -> Map<String, Value> {
    let generator = schemars::generate::SchemaSettings::draft2020_12()
        .with(|settings| settings.inline_subschemas = true)
        .into_generator();

    generator
        .into_root_schema_for::<T>()
        .to_value()
        .as_object()
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use laravel::axum::http::Request;

    use super::{CalledBy, Effect, McpRequest};
    use crate::audit::Outcome;
    use crate::entrance::Agent;

    #[test]
    fn a_request_of_an_agent_shows_the_agent_and_is_logged_as_done_unless_it_suggested() {
        let (parts, ()) = Request::post("/agents/mcp")
            .header("authorization", "Bearer secret")
            .body(())
            .expect("a request")
            .into_parts();
        let request = McpRequest::from_agent(parts, Agent::new("job:42").in_session("support"));

        let shown = format!("{request:?}");
        assert!(
            shown.contains(r#"agent: Agent { principal: "job:42", session: Some("support") }"#),
            "{shown}"
        );
        assert!(!shown.contains("secret"), "{shown}");
        assert!(request.token().is_none());
        assert!(matches!(request.called_by(), CalledBy::Agent(agent) if agent.principal() == "job:42"));
        assert_eq!(request.outcome_when_done(), Outcome::Done);
        request.mark_as_suggested();
        assert_eq!(request.outcome_when_done(), Outcome::Suggested);
        request.forget_suggested();
        assert_eq!(request.outcome_when_done(), Outcome::Done);
    }

    #[test]
    fn what_a_tool_does_decides_what_clients_are_told() {
        let told = |effect: Effect| (effect.writes(), effect.is_destructive(), effect.is_idempotent());

        assert_eq!(told(Effect::Reads), (false, false, true));
        assert_eq!(told(Effect::Creates), (true, false, false));
        assert_eq!(told(Effect::Updates), (true, true, true));
        assert_eq!(told(Effect::Deletes), (true, true, true));
    }
}
