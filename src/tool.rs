use std::cell::RefCell;
use std::collections::BTreeSet;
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
use crate::messages::{ARGUMENT_UNKNOWN, ARGUMENTS_UNREADABLE};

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
#[expect(
    clippy::large_enum_variant,
    reason = "there is one per call, and it is moved once: a box would cost more than it saves"
)]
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
#[expect(
    clippy::large_enum_variant,
    reason = "there is one per call, and it is moved once: a box would cost more than it saves"
)]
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
/// A field of the call that no `arguments` reads while the tool runs and the tool's
/// [`input_schema`](Tool::input_schema) doesn't name, such as a misspelled one, is refused with [`ARGUMENT_UNKNOWN`]
/// under its own name once the tool is done, as long as it would otherwise succeed: its policy and its record come
/// first, and what a tool that writes did is rolled back. A tool that reads its arguments in two steps, the record
/// first and what to change after, needs nothing more; one that does what its transaction doesn't undo calls
/// [`refuse_unknown_arguments`] first. A schema whose `additionalProperties` isn't `false`, or that has
/// `patternProperties`, lets a client send any field. Only the fields of the call itself are checked, not those inside
/// one of them, and only what `arguments` reads in the tool's own task counts as read, not in one it spawns.
///
/// An enum can't be read with `arguments`. A tool that reads one from the [`Value`] itself has its fields checked by the
/// schema alone: those of the variant sent, and of no other, may be sent.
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

    let sent: Vec<String> = arguments.keys().cloned().collect();
    let mut unread = Vec::new();
    let mut note_unread = |path: serde_ignored::Path<'_>| {
        if let serde_ignored::Path::Map {
            parent: serde_ignored::Path::Root,
            key,
        } = path
        {
            unread.push(key);
        }
    };
    let fields = serde_ignored::Deserializer::new(Value::Object(arguments), &mut note_unread);
    let input: T = serde_path_to_error::deserialize(fields).map_err(|error| {
        let path = error.path().to_string();
        let field = if path == "." { "arguments".to_owned() } else { path };
        InvalidInput::new().with(field, lang::get!(ARGUMENTS_UNREADABLE))
    })?;

    // Outside a tool's call, as in a test of the type alone, nobody asks what was read.
    let _ = CALL.try_with(|call| {
        call.read
            .borrow_mut()
            .extend(sent.into_iter().filter(|field| !unread.contains(field)));
    });

    Ok(input)
}

/// Refuses the fields of the call that no [`arguments`] read so far, as the server does once the tool is done.
///
/// A field the tool's [`input_schema`](Tool::input_schema) names is no reason, and outside a tool's call, or for a tool
/// whose schema lets a client send any field, it refuses nothing. Call it after the last `arguments` in a tool that
/// does what the transaction of its call doesn't undo, such as writing to another database, before it does so.
///
/// ```no_run
/// # use laravel::validation::Validate;
/// # use serde::Deserialize;
/// # use serde_json::Value;
/// # #[derive(Deserialize, Validate)]
/// # struct Setting { value: String }
/// # async fn write_elsewhere(_: &str) -> laravel::Result<()> { Ok(()) }
/// async fn change_setting(input: Value) -> laravel::Result<()> {
///     let setting: Setting = laravel_rust_mcp_access::arguments(input).await?;
///     laravel_rust_mcp_access::refuse_unknown_arguments()?;
///
///     write_elsewhere(&setting.value).await
/// }
/// ```
///
/// # Errors
///
/// [`InvalidInput`] with [`ARGUMENT_UNKNOWN`] under each such field.
pub fn refuse_unknown_arguments() -> laravel::Result<()> {
    CALL.try_with(Reading::refuse_unknown).unwrap_or(Ok(()))
}

tokio::task_local! {
    /// The call of the tool that runs, for [`arguments`] to note what it read.
    static CALL: Reading;
}

/// The fields of a tool's call, those its schema names and those [`arguments`] read.
struct Reading {
    sent: Vec<String>,
    declared: BTreeSet<String>,
    read: RefCell<BTreeSet<String>>,
}

impl Reading {
    fn refuse_unknown(&self) -> laravel::Result<()> {
        let read = self.read.borrow();
        let mut unknown = InvalidInput::new();
        for field in &self.sent {
            if !self.declared.contains(field) && !read.contains(field) {
                unknown.add(field.clone(), lang::get!(ARGUMENT_UNKNOWN));
            }
        }

        if unknown.is_empty() {
            Ok(())
        } else {
            Err(unknown.into())
        }
    }
}

/// What `call` with the arguments `sent` answers, unless it succeeds with a field of `sent` that `schema` doesn't name
/// and no [`arguments`] read: then [`InvalidInput`] with [`ARGUMENT_UNKNOWN`] under each, unless `schema` lets a client
/// send others.
pub(crate) async fn refusing_unknown_fields(
    schema: &Map<String, Value>,
    sent: &Value,
    call: impl Future<Output = laravel::Result<Value>>,
) -> laravel::Result<Value> {
    let nothing = Map::new();
    let sent = sent.as_object().unwrap_or(&nothing);
    let Some(declared) = declared(schema, sent) else {
        return call.await;
    };
    let reading = Reading {
        sent: sent.keys().cloned().collect(),
        declared,
        read: RefCell::default(),
    };

    CALL.scope(reading, async {
        let value = call.await?;
        refuse_unknown_arguments()?;
        Ok(value)
    })
    .await
}

/// The fields `schema` lets `sent` have, unless it lets a client send others: also when it neither lists any nor says
/// `additionalProperties: false`. Of an enum's variants those count that `sent` could be, by the constants they name
/// such as their tag, or all when it could be none.
fn declared(schema: &Map<String, Value>, sent: &Map<String, Value>) -> Option<BTreeSet<String>> {
    let others = schema.get("additionalProperties");
    if others.is_some_and(|others| *others != Value::Bool(false)) || schema.contains_key("patternProperties") {
        return None;
    }

    let own = schema.get("properties").and_then(Value::as_object);
    let mut fields: BTreeSet<String> = own.into_iter().flat_map(Map::keys).cloned().collect();
    let variants = variants(schema, sent);
    for variant in &variants {
        match declared(variant, sent) {
            Some(theirs) => fields.extend(theirs),
            // Beside the schema's own fields, a variant that names none only says which of them go together.
            None if own.is_some() && variant.keys().all(|keyword| keyword == "required") => {}
            None => return None,
        }
    }

    (own.is_some() || others.is_some() || !variants.is_empty()).then_some(fields)
}

/// The variants of `schema` that `sent` could be, or all when it could be none.
fn variants<'a>(schema: &'a Map<String, Value>, sent: &Map<String, Value>) -> Vec<&'a Map<String, Value>> {
    let all: Vec<_> = ["oneOf", "anyOf"]
        .iter()
        .filter_map(|keyword| schema.get(*keyword)?.as_array())
        .flatten()
        .filter_map(Value::as_object)
        .collect();
    let fitting: Vec<_> = all.iter().copied().filter(|variant| could_be(variant, sent)).collect();

    if fitting.is_empty() { all } else { fitting }
}

/// Whether `variant` is an object and `sent` has no other value where it names a constant.
fn could_be(variant: &Map<String, Value>, sent: &Map<String, Value>) -> bool {
    let is_object = variant.get("type").is_none_or(|kind| *kind == "object");
    let mut properties = variant
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten();

    is_object
        && properties.all(|(name, property)| match (property.get("const"), sent.get(name)) {
            (Some(constant), Some(value)) => constant == value,
            _ => true,
        })
}

/// The JSON Schema of `T` as a tool's [`input_schema`](Tool::input_schema), derived with `schemars`, and saying with
/// `additionalProperties: false` that a call with a field it doesn't name is refused.
///
/// The schema of an enum doesn't say so: its fields stand in the `oneOf` of its variants, which `additionalProperties`
/// beside it would all rule out. A field the variant sent doesn't have is refused all the same.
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

    let mut schema = generator
        .into_root_schema_for::<T>()
        .to_value()
        .as_object()
        .cloned()
        .unwrap_or_default();
    if !schema.contains_key("oneOf") && !schema.contains_key("anyOf") {
        schema.entry("additionalProperties").or_insert(Value::Bool(false));
    }

    schema
}

#[cfg(test)]
mod tests {
    use laravel::axum::http::Request;

    use serde_json::{Map, Value, json};

    use super::{CalledBy, Effect, McpRequest, declared, schema};
    use crate::audit::Outcome;
    use crate::entrance::Agent;

    #[test]
    fn a_schema_declares_its_properties_unless_it_lets_a_client_send_others() {
        let declares = |schema: Value| {
            let fields = declared(schema.as_object().expect("an object"), &Map::new())?;
            Some(fields.into_iter().collect())
        };
        let names = Some(vec!["name".to_owned()]);

        assert_eq!(declares(json!({ "properties": { "name": {} } })), names);
        assert_eq!(
            declares(json!({ "properties": { "name": {} }, "additionalProperties": false })),
            names
        );
        assert_eq!(declares(json!({ "properties": {} })), Some(Vec::new()));
        assert_eq!(declares(json!({ "additionalProperties": false })), Some(Vec::new()));
        assert_eq!(
            declares(json!({ "properties": { "name": {} }, "anyOf": [{ "required": ["name"] }, { "required": [] }] })),
            names
        );
        for open in [
            json!({ "type": "object" }),
            json!({}),
            json!({ "properties": { "name": {} }, "additionalProperties": true }),
            json!({ "properties": { "name": {} }, "additionalProperties": { "type": "string" } }),
            json!({ "properties": { "name": {} }, "patternProperties": { "^x-": {} } }),
            json!({ "properties": { "name": {} }, "anyOf": [{ "$ref": "#/$defs/More" }] }),
            json!({ "oneOf": [{ "properties": { "name": {} } }, { "type": "object" }] }),
            json!({ "oneOf": [{ "properties": { "name": {} } }, { "additionalProperties": { "type": "string" } }] }),
        ] {
            assert_eq!(declares(open.clone()), None, "{open}");
        }
    }

    #[test]
    fn the_schema_of_a_struct_refuses_other_fields_and_that_of_an_enum_those_of_no_variant_sent() {
        #[derive(schemars::JsonSchema)]
        #[expect(
            clippy::empty_structs_with_brackets,
            reason = "its schema is an object, a unit struct's is null"
        )]
        struct Nothing {}

        #[derive(schemars::JsonSchema)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        #[expect(dead_code, reason = "only its schema is read")]
        enum Target {
            User { user: i64 },
            Team { team: i64 },
        }

        #[derive(schemars::JsonSchema)]
        #[expect(dead_code, reason = "only its schema is read")]
        enum Written {
            #[schemars(rename = "note")]
            Note { body: String },
            #[schemars(rename = "nothing")]
            Nothing,
        }

        assert_eq!(schema::<Nothing>()["type"], "object");
        let lets_send = |schema: &Map<String, Value>, sent: Value| {
            let fields = declared(schema, sent.as_object().expect("an object"))?;
            Some(fields.into_iter().collect::<Vec<_>>().join(" "))
        };
        assert_eq!(lets_send(&schema::<Nothing>(), json!({})).as_deref(), Some(""));

        let target = schema::<Target>();
        assert!(!target.contains_key("additionalProperties"));
        for (sent, fields) in [
            (json!({ "kind": "user", "naem": "x" }), "kind user"),
            (json!({ "kind": "team", "user": 5 }), "kind team"),
            (json!({ "kind": "robot" }), "kind team user"),
            (json!({}), "kind team user"),
        ] {
            assert_eq!(lets_send(&target, sent.clone()).as_deref(), Some(fields), "{sent}");
        }
        let optional = schema::<Option<Target>>();
        assert_eq!(
            lets_send(&optional, json!({ "kind": "team" })).as_deref(),
            Some("kind team")
        );
        assert_eq!(
            lets_send(&schema::<Written>(), json!({ "note": {} })).as_deref(),
            Some("note")
        );
    }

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
