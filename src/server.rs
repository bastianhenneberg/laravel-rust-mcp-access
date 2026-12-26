use std::panic::{self, AssertUnwindSafe};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use laravel::axum::body::Body;
use laravel::axum::http::HeaderMap;
use laravel::axum::http::header::{CONTENT_TYPE, RETRY_AFTER, WWW_AUTHENTICATE};
use laravel::axum::http::request::Parts;
use laravel::config::app::App;
use laravel::db;
use laravel::feature;
use laravel::model::ModelNotFound;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit, TooManyAttempts};
use laravel::task;
use laravel::validation::InvalidInput;
use laravel_rust_api_tokens::{ApiToken, Authentication, Rejection, authenticate_for};
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResult, ContentBlock, DiscoverResult, ErrorCode, ErrorData,
    Implementation, InitializeResult, ListToolsResult, ProtocolVersion, RequestId, ServerCapabilities,
    Tool as ListedTool, ToolAnnotations, ToolsCapability,
};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::area::{Access, McpArea, McpHolder, Reach, WRITE};
use crate::audit::{self, Outcome, SecretFields};
use crate::entrance::{Agent, Caller, EntranceTools, McpEntrance};
use crate::host::{Refused, TrustedHosts};
use crate::notice::Notice;
use crate::oversight::Holder;
use crate::resource::{self, AuthorizationServer, challenge, insufficient_scope};
use crate::settings::{AreaState, McpSettings};
use crate::token::{self, Client};
use crate::tool::{self, CurrentCaller, McpRequest, Tool, ToolPanicked, Tools};

/// How many requests a token holder may send to `/mcp`, as
/// [`McpAccessServiceProvider::limit`](crate::McpAccessServiceProvider::limit) sets it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TokenLimit(pub(crate) Limit);

impl Default for TokenLimit {
    fn default() -> Self {
        Self(Limit::per_minute(50))
    }
}

/// The versions that carry their version in every request, in order of preference.
const STATELESS: [ProtocolVersion; 1] = [ProtocolVersion::V_2026_07_28];
/// The versions that begin with `initialize`, newest first.
const INITIALIZED: [ProtocolVersion; 2] = [ProtocolVersion::V_2025_11_25, ProtocolVersion::V_2025_06_18];
const VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_META: &str = "io.modelcontextprotocol/clientInfo";
const CAPABILITIES_META: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_META: &str = "io.modelcontextprotocol/serverInfo";
/// The largest answer of a reading tool, as JSON. A model that gets more fills its context with it; it is told to ask
/// for less instead.
const LARGEST_ANSWER: usize = 1024 * 1024;

/// How long a writing call that the database ended for a conflict with another waits before it runs again, once per
/// pause: a call run again at once meets the same other call, which on SQLite, with one writer at a time, still holds
/// the database.
const PAUSES: [Duration; 2] = [Duration::from_millis(50), Duration::from_millis(150)];

/// Answers every MCP request at the route [`routes`](crate::routes) gives it.
pub(crate) async fn serve<U: McpHolder + 'static>(
    parts: Parts,
    read: Result<Request, laravel::Error>,
) -> laravel::Result<Response> {
    let (request, message) = received(&parts, read)?;
    let id = id_of(message.as_ref());
    if let Some(refusal) = refusal(&request, &id).await? {
        return Ok(refusal);
    }

    let server = laravel::resolve::<AuthorizationServer>().await?;
    let base = server.base(&*laravel::resolve::<TrustedHosts>().await?);
    let Authentication {
        token, holder: user, ..
    } = match authenticate_for::<U>(&request, &resource::resource(&base)).await {
        Ok(Ok(authenticated)) => authenticated,
        Ok(Err(rejection)) => return Err(challenge::<U::Area>(rejection, &server, &base)),
        Err(error) => return over_a_limit(&error, &id).ok_or(error),
    };
    tool::begin_call(CurrentCaller::Token(token.clone())).await;
    if !user.may_use_mcp().await? {
        return Err(challenge::<U::Area>(Rejection::Invalid, &server, &base));
    }
    let limit = laravel::resolve::<TokenLimit>().await?.0;
    if let Err(limited) = rate_limit::attempt(&format!("mcp:{}", Holder::of(&user)?), limit).await? {
        let answer = async { throttled(&limited, &id, |notice| user.translate(notice)) };
        return Ok(user.speaking(answer).await);
    }
    let introducing = message.as_ref().and_then(|message| message.get("method")) == Some(&Value::from("initialize"));
    token::note_client(&token, client(&request, message.as_ref()), introducing).await?;
    // One query reads every switch, the areas' among them, and stores the defaults of those never set. A request
    // without a working token reads the endpoint's own switch alone.
    feature::all().await?;

    let reached = reached(&user, &token).await?;
    let tools = laravel::resolve::<Tools<U>>().await?;
    let switched_off = switched_off(&tools).await?;

    // Asking the holder costs the application a query, so only the methods that offer tools ask.
    let may_step_up = offers_tools(message.as_ref())
        && !token.can(WRITE)
        && resource::may_step_up(&token, &server, &base)
        && user.may_grant(&WRITE).await?;

    let session = Session {
        writes: token.can(WRITE),
        step_up: may_step_up.then_some(base),
        user,
        reached,
        switched_off,
        settings: McpSettings::current().await?,
        tools: &tools,
        closed: |_, _| None,
        secrets: laravel::resolve::<SecretFields>().await?,
        request: McpRequest::through_token(parts, token),
    };

    Ok(session.user.speaking(session.respond(&request, message)).await)
}

/// Answers every MCP request at the route [`entrance_routes`](crate::entrance_routes) gives the entrance `E`: as
/// [`serve`], for the caller `E` checked, and never with `401`, `WWW-Authenticate`, `429` or a `5xx`.
///
/// Nothing here interprets the body before the caller is known, so a request the check turns away gets `403` whatever
/// it holds: the check gets the bytes as they came, whatever the `Content-Type` says. Reading them, the check and the
/// rest run as a task of their own within [`McpEntrance::TIME_LIMIT`]: past it, or when it panics, a known caller still
/// gets an answer of the protocol's, any other, such as one whose body never arrives whole, `403`.
pub(crate) async fn serve_entrance<E: McpEntrance>(parts: Parts, body: Body) -> laravel::Result<Response> {
    if let Some(refusal) = refusal(&unread(&parts), &Value::Null).await? {
        return Ok(refusal);
    }

    let known = Arc::new(OnceLock::new());
    let answered = task::spawn(task::timeout(
        E::TIME_LIMIT,
        answer_caller::<E>(parts, body, Arc::clone(&known)),
    ))
    .await;
    // Before the caller is known, a request that takes too long or panics is turned away like any unknown one.
    let known = known.get();
    match answered {
        Ok(Ok(answered)) => answered,
        Ok(Err(_)) => {
            tracing::warn!(
                entrance = E::NAME,
                seconds = E::TIME_LIMIT.as_secs_f64(),
                "an MCP request at an entrance took longer than its time limit"
            );
            Ok(known.map_or_else(
                || turned_away(&Value::Null, CALLER_REFUSED),
                |known| known.late(&known.took_too_long, None),
            ))
        }
        Err(panicked) => {
            laravel::report(laravel::Error::msg(format!(
                "an MCP request at the entrance `{}` panicked: {panicked}",
                E::NAME
            )));
            Ok(known.map_or_else(
                || turned_away(&Value::Null, CALLER_REFUSED),
                |known| known.late(&known.failed, None),
            ))
        }
    }
}

/// What the client of an entrance reads when its caller is turned away.
const CALLER_REFUSED: &str = "The caller isn't allowed here.";

/// The request with its body read as the bytes that came, up to the route's limit, whatever its `Content-Type` says:
/// the framework would read a multipart form into fields and refuse JSON it can't parse, and neither is what a
/// signature over the body covers. The `Content-Type` is the client's still, for the check and the protocol to read.
async fn as_sent(parts: &Parts, body: Body) -> laravel::Result<Request> {
    let mut untyped = parts.clone();
    untyped.headers.remove(CONTENT_TYPE);
    let mut request = Request::from_http(laravel::axum::http::Request::from_parts(untyped, body));
    request.load_input().await?;

    let mut read = request.into_http();
    read.headers_mut().clone_from(&parts.headers);
    Ok(Request::from_http(read))
}

/// The request without its body, for the host check, which reads only the head, and for a body that can't be read.
fn unread(parts: &Parts) -> Request {
    Request::from_http(laravel::axum::http::Request::from_parts(parts.clone(), Body::empty()))
}

/// What is known of a request once its caller is: enough to answer it in the protocol's terms, in the holder's
/// language, when it takes too long or fails.
struct Known {
    id: Value,
    calls_a_tool: bool,
    stateless: bool,
    took_too_long: String,
    failed: String,
}

impl Known {
    /// An answer that is no tool's or method's own, with `200`: for a call of a tool as the tool's error (`isError`),
    /// so that a model reads it, for any other request as the JSON-RPC error for its `id`.
    fn late(&self, text: &str, data: Option<Value>) -> Response {
        if self.calls_a_tool {
            let mut result = CallToolResult::error(vec![ContentBlock::text(text)]);
            result.structured_content = data;
            return success(self.stateless, &self.id, to_value(&result));
        }

        error(
            StatusCode::OK,
            &self.id,
            &ErrorData::new(ErrorCode(REFUSED), text.to_owned(), data),
        )
    }
}

/// The answer to a request at the entrance `E` from its body on: who calls, then what they asked. Once the caller is
/// known, in `known`, an error is answered as [`Known::late`] says, and reported; before, the request is turned away.
async fn answer_caller<E: McpEntrance>(
    parts: Parts,
    body: Body,
    known: Arc<OnceLock<Known>>,
) -> laravel::Result<Response> {
    let request = match as_sent(&parts, body).await {
        Ok(request) => request,
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => return Err(error),
        // A body that doesn't arrive whole reaches the check as none, which no signature covers.
        Err(error) if error.status().is_client_error() => unread(&parts),
        Err(error) => {
            laravel::report(error);
            return Ok(turned_away(&Value::Null, CALLER_REFUSED));
        }
    };

    let caller = match E::caller(&request).await {
        Ok(Some(caller)) => {
            tool::begin_call(CurrentCaller::Agent(caller.agent.clone())).await;
            caller
        }
        Ok(None) => return Ok(turned_away(&Value::Null, CALLER_REFUSED)),
        Err(error) => {
            if error.status() != StatusCode::FORBIDDEN {
                laravel::report(error);
            }
            return Ok(turned_away(&Value::Null, CALLER_REFUSED));
        }
    };

    let message = serde_json::from_slice::<Value>(request.content().map_or(&[][..], |body| body.as_ref())).ok();
    let calls_a_tool = message.as_ref().and_then(|message| message.get("method")) == Some(&Value::from("tools/call"));
    let stateless = calls_a_tool && {
        let params = message
            .as_ref()
            .and_then(|message| message.get("params"))
            .cloned()
            .unwrap_or(Value::Null);
        is_stateless(&request, "tools/call", &params).unwrap_or(false)
    };
    let holder = &caller.holder;
    let (took_too_long, failed) = holder
        .speaking(async { (holder.translate(Notice::TookTooLong), holder.translate(Notice::Failed)) })
        .await;
    let known = known.get_or_init(|| Known {
        id: id_of(message.as_ref()),
        calls_a_tool,
        stateless,
        took_too_long,
        failed,
    });

    match serve_caller::<E>(parts, &request, message, caller, known).await {
        Err(error) => {
            laravel::report(error);
            Ok(known.late(&known.failed, None))
        }
        answered => answered,
    }
}

/// The answer to a request at the entrance `E` from `caller`, as [`serve`] gives one to a token's holder.
async fn serve_caller<E: McpEntrance>(
    parts: Parts,
    request: &Request,
    message: Option<Value>,
    Caller { holder, agent, access }: Caller<E::Holder>,
    known: &Known,
) -> laravel::Result<Response> {
    if !feature::active(crate::endpoint).await? {
        return Ok(laravel::abort(404).into_response());
    }
    let whose = Holder::of(&holder)?;
    let counted = agent
        .session()
        .map_or_else(|| whose.to_string(), |session| format!("{whose}:session:{session}"));
    if let Err(limited) = rate_limit::attempt(&format!("mcp:{}:{counted}", E::NAME), E::LIMIT).await? {
        let seconds = seconds_to_wait(&limited);
        let answer = async {
            known.late(
                &waiting(Some(seconds), |notice| holder.translate(notice)),
                Some(serde_json::json!({ "retryAfter": seconds })),
            )
        };
        return Ok(holder.speaking(answer).await);
    }
    feature::all().await?;

    let reached = reached_by(&holder, &agent).await?;
    let tools = laravel::resolve::<EntranceTools<E>>().await?;
    let switched_off = switched_off(&tools.tools).await?;

    let session = Session {
        writes: access == Access::ReadWrite,
        step_up: None,
        user: holder,
        reached,
        switched_off,
        settings: McpSettings::current().await?,
        tools: &tools.tools,
        closed: E::closed,
        secrets: laravel::resolve::<SecretFields>().await?,
        request: McpRequest::from_agent(parts, agent),
    };

    Ok(session.user.speaking(session.respond(request, message)).await)
}

/// The request's id, read before the session reads the message: only an id the protocol allows is sent back, as the
/// session does.
fn id_of(message: Option<&Value>) -> Value {
    message
        .and_then(|message| message.get("id"))
        .filter(|id| RequestId::deserialize(*id).is_ok())
        .cloned()
        .unwrap_or_default()
}

/// Whether the message asks for the tools or calls one.
fn offers_tools(message: Option<&Value>) -> bool {
    matches!(
        message
            .and_then(|message| message.get("method"))
            .and_then(Value::as_str),
        Some("tools/list" | "tools/call")
    )
}

/// The request and its message: a body that isn't JSON is the protocol's parse error, which the framework would answer
/// in its own words, so it gets no message instead.
fn received(parts: &Parts, read: Result<Request, laravel::Error>) -> laravel::Result<(Request, Option<Value>)> {
    match read {
        Ok(request) => {
            let message = serde_json::from_slice::<Value>(request.content().map_or(&[][..], |body| body.as_ref())).ok();
            Ok((request, message))
        }
        Err(error) if error.status() == StatusCode::BAD_REQUEST => Ok((unread(parts), None)),
        Err(error) => Err(error),
    }
}

/// The answer to a request for a host or from an origin the endpoint doesn't answer for, if it is one.
async fn refusal(request: &Request, id: &Value) -> laravel::Result<Option<Response>> {
    let config = laravel::config();
    let trusted_hosts = laravel::resolve::<TrustedHosts>().await?;
    if let Err(refused) = trusted_hosts.admit(request.headers(), request.uri(), &config.section::<App>().url) {
        match refused {
            Refused::Host(host) => tracing::warn!(
                host,
                "The MCP endpoint refused a request for a host other than APP_URL's; name it with \
                 McpAccessServiceProvider::trust_hosts if clients reach the endpoint there."
            ),
            Refused::Unreadable => tracing::warn!(
                "The MCP endpoint refused a request whose host it can't read: none, one it can't parse, Host sent twice, \
                 one with user info, or an unreadable X-Forwarded-Host."
            ),
        }
        return Ok(Some(turned_away(id, "The MCP endpoint doesn't answer for this host.")));
    }
    if !same_origin(request.headers(), laravel::url::to("/").trim_end_matches('/')) {
        return Ok(Some(turned_away(
            id,
            "The MCP endpoint doesn't answer for this origin.",
        )));
    }

    Ok(None)
}

/// The areas `token` reaches, whether switched on or not.
async fn reached<U: McpHolder>(user: &U, token: &ApiToken) -> laravel::Result<Vec<U::Area>> {
    let mut reached = Vec::new();
    for &area in U::Area::ALL {
        if token::reaches(user, token, area).await? {
            reached.push(area);
        }
    }

    Ok(reached)
}

/// The areas the holder reaches through `agent`, whether switched on or not.
async fn reached_by<U: McpHolder>(holder: &U, agent: &Agent) -> laravel::Result<Vec<U::Area>> {
    let mut reached = Vec::new();
    for &area in U::Area::ALL {
        if holder.may_reach(area, Reach::Agent(agent)).await? {
            reached.push(area);
        }
    }

    Ok(reached)
}

/// The tools that aren't there right now, by name.
async fn switched_off<U: McpHolder>(tools: &Tools<U>) -> laravel::Result<Vec<&'static str>> {
    let mut switched_off = Vec::new();
    for tool in tools.iter() {
        if !tool.is_switched_on().await? {
            switched_off.push(tool.name());
        }
    }

    Ok(switched_off)
}

struct Session<'a, U: McpHolder + 'static> {
    user: U,
    /// The areas the token or the agent reaches, whether switched on or not.
    reached: Vec<U::Area>,
    /// Whether the token or the agent may write.
    writes: bool,
    /// Where the endpoint is for this request, as [`AuthorizationServer::base`] says, when the token only reads but its
    /// client may sign in again to write: the tools that write are offered then, and calling one asks for [`WRITE`].
    step_up: Option<String>,
    /// The tools that aren't there right now, by name.
    switched_off: Vec<&'static str>,
    settings: McpSettings,
    tools: &'a Tools<U>,
    /// What a caller reads who calls one of [`tools`](Self::tools) it may not use now, as [`McpEntrance::closed`] says.
    closed: fn(&U, U::Area) -> Option<String>,
    secrets: Inject<SecretFields>,
    request: McpRequest,
}

impl<U: McpHolder + 'static> Session<'_, U> {
    async fn respond(&self, request: &Request, message: Option<Value>) -> Response {
        let Some(message) = message else {
            return error(
                StatusCode::BAD_REQUEST,
                &Value::Null,
                &ErrorData::new(ErrorCode::PARSE_ERROR, "Parse error", None),
            );
        };
        let Some(message) = message.as_object() else {
            // Batches are gone from the protocol since 2025-06-18.
            return error(StatusCode::BAD_REQUEST, &Value::Null, &invalid_request());
        };
        let Some(id) = message.get("id").cloned() else {
            return StatusCode::ACCEPTED.into_response();
        };
        // A request's id is text or a whole number, never null.
        if RequestId::deserialize(&id).is_err() {
            return error(StatusCode::BAD_REQUEST, &Value::Null, &invalid_request());
        }
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return error(StatusCode::BAD_REQUEST, &id, &invalid_request());
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);

        let stateless = match is_stateless(request, method, &params) {
            Ok(stateless) => stateless,
            Err(refused) => return error(StatusCode::BAD_REQUEST, &id, &refused),
        };

        let answer = match method {
            "initialize" => Ok(initialize(&params)),
            "server/discover" => Ok(to_value(&DiscoverResult::new(
                STATELESS.into_iter().chain(INITIALIZED).collect(),
                capabilities(),
            ))),
            "ping" => Ok(Value::Object(Map::new())),
            "tools/list" => Ok(to_value(&listed(self.list(), stateless))),
            "tools/call" => self.call(params).await,
            _ => Err(Unanswered::Error(ErrorData::new(
                ErrorCode::METHOD_NOT_FOUND,
                "Method not found",
                None,
            ))),
        };

        match answer {
            Ok(result) => success(stateless, &id, result),
            Err(Unanswered::NeedsWrite) => self.needs_write(&id),
            Err(Unanswered::Error(data)) if stateless && data.code == ErrorCode::METHOD_NOT_FOUND => {
                error(StatusCode::NOT_FOUND, &id, &data)
            }
            Err(Unanswered::Error(data)) => error(StatusCode::OK, &id, &data),
        }
    }

    /// The `403` for a tool that writes, called with a token that only reads, with the scope its client asks for when
    /// it signs in again (MCP authorization, step-up).
    fn needs_write(&self, id: &Value) -> Response {
        let refused = error(
            StatusCode::FORBIDDEN,
            id,
            &ErrorData::new(ErrorCode(REFUSED), self.user.translate(Notice::NeedsWrite), None),
        );

        match (&self.step_up, self.request.token()) {
            (Some(base), Some(token)) => refused.with_header(WWW_AUTHENTICATE, insufficient_scope(token, base)),
            _ => refused,
        }
    }

    /// The tools this token or agent may use: within its areas, which its holder may still reach (and for a token
    /// grant) and which are switched on, and only reading unless the area is fully on and it may write, or may
    /// [step up](Self::step_up).
    fn usable(&self) -> Vec<&Arc<dyn Tool<U>>> {
        let writes = self.writes || self.step_up.is_some();
        let reached: Vec<(U::Area, bool)> = self
            .reached
            .iter()
            .filter_map(|&area| {
                let state = self.settings.state(area);
                (state != AreaState::Off).then_some((area, state == AreaState::On && writes))
            })
            .collect();

        self.tools
            .iter()
            .filter(|tool| !self.switched_off.contains(&tool.name()))
            .filter(|tool| {
                reached
                    .iter()
                    .find(|(area, _)| *area == tool.area())
                    .is_some_and(|&(_, may_write)| may_write || !tool.effect().writes())
            })
            .collect()
    }

    fn list(&self) -> Vec<ListedTool> {
        self.usable()
            .into_iter()
            .map(|tool| {
                let effect = tool.effect();
                ListedTool::new(tool.name(), tool.description(&self.user), tool.input_schema()).with_annotations(
                    ToolAnnotations::new()
                        .read_only(!effect.writes())
                        .destructive(effect.is_destructive())
                        .idempotent(effect.is_idempotent())
                        .open_world(false),
                )
            })
            .collect()
    }

    async fn call(&self, params: Value) -> Result<Value, Unanswered> {
        let called: CallToolRequestParams =
            serde_json::from_value(params).map_err(|error| ErrorData::invalid_params(error.to_string(), None))?;
        let name = called.name.as_ref();
        let arguments = called.arguments.map_or(Value::Null, Value::Object);
        // A tool this token may not use answers like one that doesn't exist, unless the entrance says it is closed.
        let Some(tool) = self.usable().into_iter().find(|tool| tool.name() == name) else {
            let closed = self
                .tools
                .iter()
                .find(|tool| tool.name() == name)
                .and_then(|tool| (self.closed)(&self.user, tool.area()));
            return match closed {
                Some(text) => Ok(to_value(&CallToolResult::error(vec![ContentBlock::text(text)]))),
                None => Err(ErrorData::invalid_params(format!("Unknown tool: {name}"), None).into()),
            };
        };
        if tool.effect().writes() && !self.writes {
            tracing::info!(tool = name, "an MCP client is asked to sign in again to allow writing");
            return Err(Unanswered::NeedsWrite);
        }

        let schema = tool.input_schema();
        if !tool.effect().writes() {
            let call = tool.call(&self.user, arguments.clone(), &self.request);
            let done = unless_it_panics(name, tool::refusing_unknown_fields(&schema, &arguments, call)).await;
            if let Ok(value) = &done
                && let bytes = json_length(value)
                && bytes > LARGEST_ANSWER
            {
                tracing::warn!(
                    tool = name,
                    bytes,
                    "an MCP tool's answer is over 1 MiB, and the client is asked for less"
                );
                return Ok(self.notice(Notice::TooLarge));
            }
            return Ok(self.answer(done).0);
        }

        let secrets = self.secrets.and_arguments(tool.secret_arguments());
        let logged = audit::loggable(&schema, &arguments, &secrets);
        // The action and its entry in the log are written together, or neither is: again from the start when the
        // database ends the transaction for a conflict with another, as a tool's own retries can't inside this one.
        let mut pauses = PAUSES.into_iter();
        let done = loop {
            self.request.forget_suggested();
            let done = db::transaction(async |_| {
                let call = tool.call(&self.user, arguments.clone(), &self.request);
                let value = unless_it_panics(name, tool::refusing_unknown_fields(&schema, &arguments, call)).await?;
                audit::record(
                    &self.user,
                    &self.request,
                    name,
                    &logged,
                    self.request.outcome_when_done(),
                )
                .await?;
                Ok(value)
            })
            .await;
            match (&done, pauses.next()) {
                (Err(error), Some(pause)) if conflict_in(error).is_some() => task::sleep(pause).await,
                _ => break done,
            }
        };
        let failed = done.is_err();
        let (result, outcome) = self.answer(done);
        if failed {
            // In a transaction, as the database runs a single write again when the connection breaks after it: the log
            // would hold the call twice.
            db::transaction(async |_| audit::record(&self.user, &self.request, name, &logged, outcome).await)
                .await
                .map_err(internal)?;
        }

        Ok(result)
    }

    /// The client's answer to a tool's result, and how the call ended.
    fn answer(&self, done: laravel::Result<Value>) -> (Value, Outcome) {
        let error = match done {
            Ok(value) => return (to_value(&called(value)), Outcome::Done),
            Err(error) => error,
        };

        if let Some(errors) = error.downcast_ref::<InvalidInput>() {
            let errors = self.user.translate_errors(errors.clone());
            let text = errors
                .errors()
                .iter()
                .flat_map(|(field, messages)| messages.iter().map(move |message| format!("{field}: {message}")))
                .collect::<Vec<_>>()
                .join("\n");
            let mut result = CallToolResult::error(vec![ContentBlock::text(text)]);
            result.structured_content = Some(serde_json::json!({ "errors": errors.errors() }));
            return (to_value(&result), Outcome::Invalid);
        }

        if error.status() == StatusCode::TOO_MANY_REQUESTS {
            let seconds = error.downcast_ref::<TooManyAttempts>().map(seconds_to_wait);
            let text = waiting(seconds, |notice| self.user.translate(notice));
            let mut result = CallToolResult::error(vec![ContentBlock::text(text)]);
            result.structured_content = seconds.map(|seconds| serde_json::json!({ "retryAfter": seconds }));
            return (to_value(&result), Outcome::Denied);
        }

        if let Some(conflict) = conflict_in(&error) {
            // The error itself names the statement, which may hold values written into it: the log keeps its kind.
            tracing::warn!(
                attempts = PAUSES.len() + 1,
                kind = ?conflict.kind,
                sqlstate = conflict.code.as_deref(),
                mysql_errno = conflict.mysql_errno,
                "an MCP tool's call kept meeting others at the same time"
            );
            return (self.notice(Notice::Conflict), Outcome::Failed);
        }

        // Who calls was settled before the tool ran, so its `401` is a mistake of the tool's.
        if error.status().is_client_error() && error.status() != StatusCode::UNAUTHORIZED {
            return (self.refusal(error), Outcome::Denied);
        }

        laravel::report(error);
        (self.notice(Notice::Failed), Outcome::Failed)
    }

    /// The client's answer to a tool that turned the call away with a `4xx`: the reason it gave, or the holder's own
    /// words for the status.
    fn refusal(&self, error: laravel::Error) -> Value {
        let notice = Notice::for_refusal(error.status());

        match reason_for_refusal(error) {
            Some(reason) => to_value(&CallToolResult::error(vec![ContentBlock::text(reason)])),
            None => self.notice(notice),
        }
    }

    /// The client's answer when the tool's result is left out: `notice` in the user's language.
    fn notice(&self, notice: Notice) -> Value {
        let text = self.user.translate(notice);
        to_value(&CallToolResult::error(vec![ContentBlock::text(text)]))
    }
}

/// The database's error, when it ended the call's transaction for a conflict with another at the same time: a
/// deadlock, a serialization failure, a lock it waited for in vain, a row changed since it was read (MySQL and MariaDB)
/// or a database busy or locked (SQLite). The same errors [`db::transaction_with_attempts`] runs again for.
fn conflict_in(error: &laravel::Error) -> Option<&db::ServerError> {
    error
        .downcast_ref::<db::DatabaseError>()
        .and_then(db::DatabaseError::as_server_error)
        .filter(|server| {
            matches!(
                server.kind,
                db::ErrorKind::Deadlock
                    | db::ErrorKind::SerializationFailure
                    | db::ErrorKind::Busy
                    | db::ErrorKind::Locked
            ) || matches!(server.mysql_errno, Some(1020 | 1205 | 1213))
        })
}

/// The words a framework's policy uses when it says no without a reason of its own.
const UNAUTHORIZED: &str = "This action is unauthorized.";

/// Why a tool turned the call away: the message of the error itself, such as `abort_with(409, …)`, `Access::deny(…)`,
/// `Error::new(403, …)` or a type's `#[status(403)]` gives it, without the context a developer added on its way and
/// without its causes. Told only when the framework words the reason for a browser alike: an application may answer
/// the refusal's type, or one inside it, with a status of its own, and then the framework words another reason, or in
/// debug mode writes the error out whole, context and all. The context added here keeps that from ever passing for the
/// error's own words. None as well when the reason says no more than the status, which the holder's own words say
/// better, and when the words are the database's, which name a constraint, a table or a model.
fn reason_for_refusal(error: laravel::Error) -> Option<String> {
    let error = error.context("an MCP tool turned the call away");
    let reason = without_context(&error)?;
    let from_the_database = error.chain().any(|link| {
        (link.is::<db::DatabaseError>() || link.is::<ModelNotFound>() || link.is::<db::RecordNotFound>())
            && link.to_string() == reason
    });
    let worded_alike = laravel::errors::public_message(&error) == reason;
    let says_only_the_status =
        reason.is_empty() || reason == UNAUTHORIZED || Some(reason.as_str()) == error.status().canonical_reason();

    (worded_alike && !says_only_the_status && !from_the_database).then_some(reason)
}

/// The message of the error itself, without the context added to it: `error` writes that context first, each part
/// followed by `: `, as [`chain`](laravel::Error::chain) lists it before the error.
fn without_context(error: &laravel::Error) -> Option<String> {
    let written = error.to_string();
    let mut context = String::new();
    for link in error.chain() {
        let message = link.to_string();
        if written.strip_prefix(context.as_str()) == Some(message.as_str()) {
            return Some(message);
        }
        context.push_str(&message);
        context.push_str(": ");
    }

    None
}

/// Why a request gets no result.
enum Unanswered {
    /// The protocol's error, as a JSON-RPC error.
    Error(ErrorData),
    /// The tool writes and the token may only read until its client signs in again: `403` with the scope to ask for
    /// (MCP authorization, step-up).
    NeedsWrite,
}

impl From<ErrorData> for Unanswered {
    fn from(data: ErrorData) -> Self {
        Self::Error(data)
    }
}

/// Who sends the request: the client named in `initialize`, or since 2026-07-28 in every request's `_meta`, else
/// its `User-Agent`.
fn client<'a>(request: &'a Request, message: Option<&'a Value>) -> Client<'a> {
    let params = message.and_then(|message| message.get("params"));
    let introduced = params
        .and_then(|params| params.get("clientInfo"))
        .or_else(|| meta(params?, CLIENT_META))
        .and_then(|info| Introduced::deserialize(info).ok());

    match introduced {
        Some(Introduced {
            name,
            version: Some(version),
        }) => Client::Introduced(format!("{name} {version}")),
        Some(Introduced { name, version: None }) => Client::Introduced(name),
        None => request.header("user-agent").map_or(Client::Unknown, Client::Agent),
    }
}

/// A client as it introduces itself: older ones may leave out the version the protocol asks for.
#[derive(Deserialize)]
struct Introduced {
    name: String,
    version: Option<String>,
}

/// Whether a browser's request comes from the application's own pages; clients other than browsers send no origin.
/// An origin sent twice, or one that isn't visible ASCII, is no origin of ours.
fn same_origin(headers: &HeaderMap, own: &str) -> bool {
    let mut origins = headers.get_all("origin").iter();
    let Some(origin) = origins.next() else {
        return true;
    };

    origins.next().is_none() && origin.as_bytes() == own.as_bytes()
}

/// Whether the request speaks a version that carries its version in every request, checked as its version asks: since
/// 2026-07-28 the headers must say what the body says and `_meta` must name the client's capabilities; before, a
/// request after `initialize` names its version in a header, or else speaks the oldest version the server speaks.
fn is_stateless(request: &Request, method: &str, params: &Value) -> Result<bool, ErrorData> {
    let header = sole_header(request.headers(), "mcp-protocol-version")?;
    let Some(asked) = meta(params, VERSION_META) else {
        return match header {
            Some(header) if INITIALIZED.iter().any(|version| version.as_str() == header) => Ok(false),
            Some(header) if STATELESS.iter().any(|version| version.as_str() == header) => {
                Err(missing_meta(VERSION_META))
            }
            Some(header) => Err(unsupported_version(header)),
            // A client that leaves the header out after `initialize` is answered in the oldest version the server
            // speaks: the specification has a server assume 2025-03-26 then, which this one doesn't speak, and it keeps
            // no session to know the one agreed on.
            None => Ok(false),
        };
    };
    let asked = asked.as_str().unwrap_or_default();
    if !STATELESS.iter().any(|version| version.as_str() == asked) {
        return Err(unsupported_version(asked));
    }

    if header != Some(asked) {
        return Err(header_mismatch(
            "The MCP-Protocol-Version header is missing or doesn't match the body.",
        ));
    }
    if sole_header(request.headers(), "mcp-method")? != Some(method) {
        return Err(header_mismatch(
            "The Mcp-Method header is missing or doesn't match the body.",
        ));
    }
    if method == "tools/call" {
        let named = sole_header(request.headers(), "mcp-name")?.and_then(decoded);
        if named.is_none() || named.as_deref() != params.get("name").and_then(Value::as_str) {
            return Err(header_mismatch(
                "The Mcp-Name header is missing or doesn't match the body.",
            ));
        }
    }
    if !meta(params, CAPABILITIES_META).is_some_and(Value::is_object) {
        return Err(missing_meta(CAPABILITIES_META));
    }

    Ok(true)
}

fn meta<'a>(params: &'a Value, key: &str) -> Option<&'a Value> {
    params.get("_meta")?.get(key)
}

/// A header the request sends once, if at all: sent twice, a gateway might route by one value and the server read
/// the other.
fn sole_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, ErrorData> {
    let mut values = headers.get_all(name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(header_mismatch("A header is sent more than once."));
    }

    match value.to_str() {
        Ok(value) => Ok(Some(value)),
        Err(_) => Err(header_mismatch("A header holds characters it may not.")),
    }
}

/// A header's value, which a client sends as `=?base64?…?=` when it isn't plain ASCII.
fn decoded(header: &str) -> Option<String> {
    match header
        .strip_prefix("=?base64?")
        .and_then(|encoded| encoded.strip_suffix("?="))
    {
        Some(encoded) => String::from_utf8(BASE64_STANDARD.decode(encoded).ok()?).ok(),
        None => Some(header.to_owned()),
    }
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = INITIALIZED
        .into_iter()
        .find(|version| Some(version.as_str()) == asked)
        .unwrap_or(ProtocolVersion::LATEST_WITH_INITIALIZE);

    to_value(
        &InitializeResult::new(capabilities())
            .with_protocol_version(version)
            .with_server_info(implementation()),
    )
}

fn capabilities() -> ServerCapabilities {
    let mut capabilities = ServerCapabilities::default();
    capabilities.tools = Some(ToolsCapability::default());
    capabilities
}

/// The application, by its name, as the server clients see.
fn implementation() -> Implementation {
    Implementation::new(laravel::config().app.name.clone(), env!("CARGO_PKG_VERSION"))
}

/// The tools, which since 2026-07-28 say how long a client may keep the list: not at all, as a switch may change it
/// any moment, and only for this token, whose areas decide what is in it.
fn listed(tools: Vec<ListedTool>, stateless: bool) -> ListToolsResult {
    let mut listed = ListToolsResult::with_all_items(tools);
    if stateless {
        listed.ttl_ms = Some(0);
        listed.cache_scope = Some(CacheScope::Private);
    }
    listed
}

/// How long `value` is as JSON, without writing it down.
fn json_length(value: &Value) -> usize {
    struct Counted(usize);

    impl std::io::Write for Counted {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut counted = Counted(0);
    // Writing JSON values into a counter can't fail.
    let _ = serde_json::to_writer(&mut counted, value);
    counted.0
}

fn called(value: Value) -> CallToolResult {
    let text = value.to_string();
    let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
    if value.is_object() {
        result.structured_content = Some(value);
    }
    result
}

fn success(stateless: bool, id: &Value, mut result: Value) -> Response {
    if let Some(result) = result.as_object_mut() {
        // Only the newest version knows these fields.
        if stateless {
            let meta = result.entry("_meta").or_insert_with(|| Value::Object(Map::new()));
            if let Some(meta) = meta.as_object_mut() {
                meta.insert(SERVER_META.to_owned(), to_value(&implementation()));
            }
        } else {
            result.remove("resultType");
        }
    }

    Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn error(status: StatusCode, id: &Value, data: &ErrorData) -> Response {
    Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": data }))
        .into_response()
        .with_status(status)
}

/// A `429` as the JSON-RPC error for `id`, with the headers the framework gives one: MCP leaves the body of an HTTP
/// error open, and this one tells a client in its own terms how long to wait.
fn throttled(limited: &TooManyAttempts, id: &Value, translate: impl Fn(Notice) -> String) -> Response {
    let seconds = seconds_to_wait(limited);
    let data = ErrorData::new(
        ErrorCode(REFUSED),
        waiting(Some(seconds), translate),
        Some(serde_json::json!({ "retryAfter": seconds })),
    );
    let reset = laravel::now().timestamp().as_second().saturating_add_unsigned(seconds);

    error(StatusCode::TOO_MANY_REQUESTS, id, &data)
        .with_header(RETRY_AFTER, seconds)
        .with_header("x-ratelimit-limit", limited.limit())
        .with_header("x-ratelimit-remaining", 0)
        .with_header("x-ratelimit-reset", reset)
}

/// The answer to the API tokens' `429` as the JSON-RPC error for `id`, or none for any other error of theirs.
fn over_a_limit(error: &laravel::Error, id: &Value) -> Option<Response> {
    match error.downcast_ref::<TooManyAttempts>() {
        Some(limited) => Some(throttled(limited, id, Notice::english)),
        None if error.status() == StatusCode::TOO_MANY_REQUESTS => Some(crowded(id)),
        None => None,
    }
}

/// A `429` the API tokens answer when so many lookups from one address arrive at once that their limit keeps changing
/// under this one, as the JSON-RPC error for `id`: such a request waits a second, as one over the limit does.
fn crowded(id: &Value) -> Response {
    const SECONDS: u64 = 1;
    let data = ErrorData::new(
        ErrorCode(REFUSED),
        waiting(Some(SECONDS), Notice::english),
        Some(serde_json::json!({ "retryAfter": SECONDS })),
    );

    error(StatusCode::TOO_MANY_REQUESTS, id, &data).with_header(RETRY_AFTER, SECONDS)
}

/// The code of a JSON-RPC error by which the server turns a request away, among those JSON-RPC leaves to the server, as
/// the MCP SDKs answer a refused host.
const REFUSED: i32 = -32000;

/// Whole seconds until the limit allows the next attempt, as `Retry-After` gives them.
fn seconds_to_wait(limited: &TooManyAttempts) -> u64 {
    let wait = std::time::Duration::from(limited.retry_after());

    u64::try_from(wait.as_millis().div_ceil(1_000))
        .unwrap_or(u64::MAX)
        .max(1)
}

/// What a client reads when it has to wait, in the holder's language.
fn waiting(seconds: Option<u64>, translate: impl Fn(Notice) -> String) -> String {
    translate(seconds.map_or(Notice::TooManyAttempts, |seconds| Notice::TryAgainIn { seconds }))
}

/// A `403` before the request is authenticated, for a host or an origin the endpoint doesn't answer for: a JSON-RPC
/// error for the request's `id`, or for none when its body can't be read, as the endpoint's other errors come.
fn turned_away(id: &Value, message: &'static str) -> Response {
    error(
        StatusCode::FORBIDDEN,
        id,
        &ErrorData::new(ErrorCode(REFUSED), message, None),
    )
}

fn invalid_request() -> ErrorData {
    ErrorData::new(ErrorCode::INVALID_REQUEST, "Invalid request", None)
}

fn header_mismatch(message: &'static str) -> ErrorData {
    ErrorData::new(ErrorCode::HEADER_MISMATCH, message, None)
}

fn missing_meta(key: &str) -> ErrorData {
    ErrorData::invalid_params(format!("The request's _meta lacks {key}."), None)
}

fn unsupported_version(requested: &str) -> ErrorData {
    let supported: Vec<&str> = STATELESS
        .iter()
        .chain(&INITIALIZED)
        .map(ProtocolVersion::as_str)
        .collect();
    ErrorData::new(
        ErrorCode::UNSUPPORTED_PROTOCOL_VERSION,
        "Unsupported protocol version",
        Some(serde_json::json!({ "supported": supported, "requested": requested })),
    )
}

fn internal(error: laravel::Error) -> ErrorData {
    laravel::report(error);
    ErrorData::internal_error("Internal error", None)
}

/// The call of the tool `tool`, with a panic in it as its error, [`ToolPanicked`]: the call's transaction rolls back,
/// and the failure is reported, logged and answered as any other, so the log has no gap.
async fn unless_it_panics(tool: &str, call: impl Future<Output = laravel::Result<Value>>) -> laravel::Result<Value> {
    Unwinding {
        tool,
        call: Box::pin(call),
    }
    .await
}

/// A future that ends with an error where the call it runs panics.
struct Unwinding<'a, F> {
    tool: &'a str,
    call: Pin<Box<F>>,
}

impl<F: Future<Output = laravel::Result<Value>>> Future for Unwinding<'_, F> {
    type Output = laravel::Result<Value>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let call = self.call.as_mut();
        panic::catch_unwind(AssertUnwindSafe(|| call.poll(cx))).unwrap_or_else(|panicked| {
            let message = panicked
                .downcast_ref::<&str>()
                .map(|message| (*message).to_owned())
                .or_else(|| panicked.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            Poll::Ready(Err(laravel::Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                ToolPanicked {
                    tool: self.tool.to_owned(),
                    message,
                },
            )))
        })
    }
}

fn to_value(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use laravel::axum::http::{HeaderMap, HeaderValue};

    use laravel::axum::body::to_bytes;
    use laravel::axum::http::StatusCode;
    use serde_json::json;

    use super::{over_a_limit, same_origin, sole_header, waiting};
    use crate::Notice;

    const OWN: &str = "https://app.example";

    fn headers(name: &'static str, values: &[&[u8]]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(name, HeaderValue::from_bytes(value).expect("a valid header value"));
        }
        headers
    }

    #[test]
    fn only_the_applications_own_origin_sent_once_or_none_may_call() {
        assert!(same_origin(&HeaderMap::new(), OWN));
        assert!(same_origin(&headers("origin", &[b"https://app.example"]), OWN));

        for refused in [
            headers("origin", &[b"https://elsewhere.example"]),
            headers("origin", &[b"https://app.example\xff"]),
            headers("origin", &["https://\u{e4}pp.example".as_bytes()]),
            headers("origin", &[b"https://app.example", b"https://app.example"]),
            headers("origin", &[b"https://app.example", b"https://elsewhere.example"]),
            headers("origin", &[b"https://elsewhere.example", b"https://app.example"]),
        ] {
            assert!(!same_origin(&refused, OWN), "{refused:?}");
        }
    }

    #[test]
    fn one_second_to_wait_is_one_second_not_one_seconds() {
        let english = |notice: Notice| notice.english();

        assert_eq!(waiting(Some(1), english), "Too many attempts. Try again in 1 second.");
        assert_eq!(waiting(Some(2), english), "Too many attempts. Try again in 2 seconds.");
        assert_eq!(waiting(None, english), "Too many attempts. Try again in a moment.");
        assert_eq!(Notice::TryAgainIn { seconds: 2 }.count(), Some(2));
        assert_eq!(Notice::TooManyAttempts.count(), None);
    }

    #[test]
    fn a_header_the_protocol_reads_counts_only_when_sent_once_in_visible_characters() {
        assert_eq!(sole_header(&HeaderMap::new(), "mcp-method").ok(), Some(None));
        assert_eq!(
            sole_header(&headers("mcp-method", &[b"ping"]), "mcp-method").ok(),
            Some(Some("ping"))
        );

        for refused in [
            headers("mcp-method", &[b"ping", b"ping"]),
            headers("mcp-method", &[b"ping", b"tools/call"]),
            headers("mcp-method", &[b"ping\xff"]),
        ] {
            assert!(sole_header(&refused, "mcp-method").is_err(), "{refused:?}");
        }
    }

    #[laravel::test]
    async fn a_crowded_429_answers_the_requests_id_and_how_long_to_wait() -> laravel::Result<()> {
        assert!(over_a_limit(&laravel::abort(500), &json!("call-7")).is_none());
        assert!(over_a_limit(&laravel::abort(401), &json!("call-7")).is_none());
        let crowded = laravel::abort(429).with_header("retry-after", "1");
        let Some(response) = over_a_limit(&crowded, &json!("call-7")) else {
            panic!("a 429 of the API tokens is answered as JSON-RPC");
        };

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()["retry-after"], "1");
        let body = to_bytes(response.into_http().into_body(), usize::MAX).await?;
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body)?,
            json!({
                "jsonrpc": "2.0",
                "id": "call-7",
                "error": {
                    "code": -32000,
                    "message": "Too many attempts. Try again in 1 second.",
                    "data": { "retryAfter": 1 },
                },
            })
        );

        Ok(())
    }
}
