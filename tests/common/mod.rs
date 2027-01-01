use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::auth::{Authenticatable, RememberToken};
use laravel::db::{self, AssertSqlSafe, DatabaseError};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::http::middleware::Timeout;
#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::model::{self, create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
#[cfg(feature = "ui")]
use laravel::view::Html;
use std::collections::HashMap;

use laravel::rate_limit::Limit;
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider, HasApiTokens, USER, text};
use laravel_rust_mcp_access::{
    Access, Agent, Asking, Called, CalledBy, Caller, CurrentCaller, Described, Effect, Holder, HolderIds,
    McpAccessServiceProvider, McpAdministration, McpArea, McpEntrance, McpHolder, McpRequest, NewToken, Notice, Reach,
    Revoked, SwitchedOn, Tool, Visible, WRITE, current_caller, issue, record_from_browser, schema,
};
use serde_json::{Map, Value};

laravel::db::migrations!(fn migrations = "tests/migrations");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Notes,
    Admin,
}

pub const NOTES: Ability = Ability::new("notes", text!("Notes")).preselected();
pub const ADMIN: Ability = Ability::new("admin", text!("Administration"));

impl McpArea for Area {
    const ALL: &'static [Self] = &[Area::Notes, Area::Admin];

    fn ability(self) -> Ability {
        match self {
            Area::Notes => NOTES,
            Area::Admin => ADMIN,
        }
    }
}

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub is_admin: bool,
    #[default]
    pub is_active: bool,
}

/// Set once the lookup of the user named "Slow" takes its time, with no query of its own running: a request dropped
/// then leaves the test's one connection as it found it, which one dropped during a query doesn't.
pub static SLOW_LOOKUP_WAITS: AtomicBool = AtomicBool::new(false);

impl HasApiTokens for User {
    type Key = i64;

    async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }

        let user = User::query().find(id).await?;
        // A lookup that takes its time, for a client that goes away during it.
        if user.as_ref().is_some_and(|user| user.name == "Slow") {
            SLOW_LOOKUP_WAITS.store(true, Ordering::SeqCst);
            laravel::task::sleep(500.milliseconds()).await;
        }

        Ok(user)
    }

    fn token_holder_id(&self) -> i64 {
        self.id
    }

    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    /// Changing things for everyone but Reader; every area, which only [`McpHolder::may_reach`] limits. Asked about
    /// writing for Unasked, it fails, to show where it isn't asked.
    fn may_grant(&self, ability: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(match self.name.as_str() {
            "Unasked" if ability.name() == WRITE.name() => Err(laravel::Error::msg("may_grant was asked")),
            name => Ok(ability.name() != WRITE.name() || name != "Reader"),
        })
    }
}

impl McpHolder for User {
    type Area = Area;

    fn holder_name(&self) -> String {
        self.name.clone()
    }

    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    /// Administration for administrators only, and not through a token they named "Everyday" nor, for Wary, who asks
    /// [`current_caller`] rather than the reach, through an agent; the notes for everyone, but not through an agent for
    /// Shy, who keeps agents out of them.
    fn may_reach(&self, area: Area, reach: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
        let everyday = matches!(reach, Reach::Through(token) if token.name == "Everyday");
        let agent_kept_out = matches!(reach, Reach::Agent(_)) && self.name == "Shy";
        async move {
            let wary_of_agents = self.name == "Wary" && matches!(current_caller().await, Some(CurrentCaller::Agent(_)));
            match self.name.as_str() {
                "Unsure" => Err(laravel::abort(401)),
                "Busy" => Err(laravel::abort(429)),
                _ => Ok(match area {
                    Area::Notes => !agent_kept_out,
                    Area::Admin => self.is_admin && !everyday && !wary_of_agents,
                }),
            }
        }
    }

    fn translate(&self, notice: Notice) -> String {
        format!("[{}] {}", notice.key(), notice.english())
    }
}

impl User {
    pub async fn named(name: &str) -> laravel::Result<Self> {
        create!(User {
            name,
            password: "secret"
        })
        .await
    }

    /// A token for `areas`, as the client sends it.
    pub async fn token(&self, areas: &[Area], access: Access) -> laravel::Result<String> {
        let new = NewToken {
            name: "Laptop".to_owned(),
            access,
            areas: areas.to_vec(),
            expires_in_days: None,
        };

        Ok(issue(self, new).await?.plain_text_token.expose().to_owned())
    }
}

/// A tool's arguments when it takes none.
pub fn no_arguments() -> Map<String, Value> {
    Map::from_iter([
        ("type".to_owned(), json!("object")),
        ("properties".to_owned(), json!({})),
    ])
}

#[model]
pub struct Note {
    pub id: i64,
    pub user_id: i64,
    pub body: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
pub struct NewNote {
    #[validate(required, max_length(20))]
    body: String,
    #[serde(default, rename = "New_Password")]
    new_password: Option<String>,
    #[serde(default)]
    color: Option<Color>,
    /// Sent and never read back: `writeOnly` in the schema.
    #[serde(default, skip_serializing)]
    reminder: Option<String>,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, Enum, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Yellow,
    Blue,
}

/// The user's notes; a note `huge` as one of more than 1 MiB, and one `1 MiB` or `1 MiB and a byte` so that the
/// answer, `{"notes":["…"]}`, is that long as JSON.
pub struct ListNotes;

impl Tool<User> for ListNotes {
    fn name(&self) -> &'static str {
        "notes_list"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, user: &User) -> String {
        format!("Your notes, {}.", user.name)
    }

    fn input_schema(&self) -> Map<String, Value> {
        no_arguments()
    }

    fn call<'a>(&'a self, user: &'a User, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let notes = Note::query().filter(Note::user_id.eq(user.id)).get().await?;

            let bodies = notes.into_iter().map(|note| match note.body.as_str() {
                "huge" => "huge ".repeat(220 * 1024),
                "1 MiB" => "x".repeat(1024 * 1024 - r#"{"notes":[""]}"#.len()),
                "1 MiB and a byte" => "x".repeat(1024 * 1024 + 1 - r#"{"notes":[""]}"#.len()),
                _ => note.body,
            });

            Ok(json!({ "notes": bodies.collect::<Vec<_>>() }))
        })
    }
}

/// Adds a note, or fails as its body asks: `hidden` as a record that isn't there, `forbidden` as a policy that refuses,
/// `only the author`, `denied`, `denied, no reason` and `with context` as refusals with and without a reason,
/// `wrapped`, `of its own status`, `refused in context`, `behind anyhow` and `closed today` as refusals caused by an
/// error of the database, `busy` as a limit of one a minute, `crowded` as a `429` that doesn't say how long to wait,
/// `paid already` and `conflict` as a `409` with and without a reason, `gone for good` as a `404` with one, `missing
/// model` and `taken` as errors of the database with a `4xx`, `signed out` as a `401`, `boom` as a bug. A note `huge`
/// answers with its body written out to more than 1 MiB.
pub struct AddNote;

/// The connection's error, which says what a client mustn't see.
fn connection_refused() -> std::io::Error {
    std::io::Error::other("connection to 10.0.0.5:5432 refused")
}

/// A refusal caused by another error, given its status by `Error::new`.
#[derive(Debug)]
pub struct Unexportable(std::io::Error);

impl Unexportable {
    fn because_of_the_database() -> Self {
        Self(connection_refused())
    }
}

impl std::fmt::Display for Unexportable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("You may not export this.")
    }
}

impl std::error::Error for Unexportable {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// A refusal caused by another error, whose type has its status.
#[derive(Debug, laravel::errors::Status)]
#[status(403)]
pub struct ExportRefused(std::io::Error);

impl ExportRefused {
    fn because_of_the_database() -> Self {
        Self(connection_refused())
    }
}

impl std::fmt::Display for ExportRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Exports are closed for this account.")
    }
}

impl std::error::Error for ExportRefused {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// A refusal of its own status, given as anyhow's context to the error of the database it comes from.
#[derive(Debug, laravel::errors::Status)]
#[status(403)]
pub struct ClosedToday;

impl std::fmt::Display for ClosedToday {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Notes are closed today.")
    }
}

impl std::error::Error for ClosedToday {}

impl Tool<User> for AddNote {
    fn name(&self) -> &'static str {
        "notes_add"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &User) -> String {
        "Adds a note.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        schema::<NewNote>()
    }

    fn secret_arguments(&self) -> &'static [&'static str] {
        &["color"]
    }

    fn call<'a>(&'a self, user: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let new: NewNote = laravel_rust_mcp_access::arguments(arguments).await?;
            let _ = (new.new_password, new.color, new.reminder);
            let note = create!(Note {
                user_id: user.id,
                body: new.body
            })
            .await?;
            match note.body.as_str() {
                "hidden" => return Err(laravel::abort(404)),
                "forbidden" => return Err(laravel::abort(403)),
                "only the author" => return Err(laravel::abort_with(403, "Only the author may change this.")),
                "denied" => laravel::auth::Access::deny("Notes are read-only on Sundays.").authorize()?,
                "denied, no reason" => laravel::auth::Access::from(false).authorize()?,
                "wrapped" => return Err(laravel::Error::new(403, Unexportable::because_of_the_database())),
                "of its own status" => return Err(ExportRefused::because_of_the_database().into()),
                "behind anyhow" => {
                    return Err(anyhow::Error::new(ExportRefused::because_of_the_database())
                        .context("export of note 7 at /srv/app/src/export.rs")
                        .into());
                }
                "refused in context" => {
                    return Err::<Value, laravel::Error>(ExportRefused::because_of_the_database().into())
                        .context("note 7 at /srv/app/src/notes.rs, SELECT body FROM notes");
                }
                "closed today" => return Err(anyhow::Error::new(connection_refused()).context(ClosedToday).into()),
                "with context" => {
                    return Err(laravel::abort_with(403, "Only the author may change this."))
                        .context("note 7 at /srv/app/src/notes.rs is locked by row lock 4711");
                }
                "busy" => {
                    for _ in 0..2 {
                        laravel::rate_limit::attempt("notes", laravel::rate_limit::Limit::per_minute(1)).await??;
                    }
                }
                "paid already" => {
                    return Err(laravel::abort_with(409, "The invoice is paid already."))
                        .context("invoice 7 at /srv/app/src/invoices.rs");
                }
                "conflict" => return Err(laravel::abort(409)),
                "gone for good" => return Err(laravel::abort_with(404, "That note was deleted.")),
                "missing model" => drop(Note::find_or_fail(note.id + 1000).await?),
                "taken" => {
                    let taken = "duplicate key value violates unique constraint \"notes_pkey\" of notes";
                    return Err(laravel::Error::new(409, DatabaseError::Protocol(taken.to_owned())));
                }
                "signed out" => return Err(laravel::abort_with(401, "Sign in at /srv/app first.")),
                "crowded" => return Err(laravel::abort(429)),
                "boom" => return Err(std::io::Error::other("boom").into()),
                "huge" => return Ok(json!({ "id": note.id, "body": "huge ".repeat(220 * 1024) })),
                _ => {}
            }

            Ok(json!({ "id": note.id }))
        })
    }
}

/// Adds a note for its user to confirm: a suggestion, which the log tells from a note added. The first call that
/// suggests "Retried" meets a conflict after it suggested, as when the database ends the transaction for another call's
/// change, and run again adds the note itself. Only on PostgreSQL: the others raise a conflict only from a procedure,
/// which a test's transaction can't create on MySQL and MariaDB.
pub struct SuggestNote;

/// Whether [`SuggestNote`] met its conflict already.
static MET_A_CONFLICT: AtomicBool = AtomicBool::new(false);

impl Tool<User> for SuggestNote {
    fn name(&self) -> &'static str {
        "notes_suggest"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &User) -> String {
        "Suggests a note.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        schema::<NewNote>()
    }

    fn call<'a>(&'a self, user: &'a User, arguments: Value, request: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let new: NewNote = laravel_rust_mcp_access::arguments(arguments).await?;
            if new.body == "Retried" {
                if !MET_A_CONFLICT.swap(true, Ordering::SeqCst) {
                    request.mark_as_suggested();
                    db::default_connection()?
                        .query(AssertSqlSafe(
                            "DO $$ BEGIN RAISE EXCEPTION 'could not serialize access' USING ERRCODE = '40001'; END $$",
                        ))
                        .unprepared()
                        .await?;
                }
                let note = create!(Note {
                    user_id: user.id,
                    body: new.body
                })
                .await?;
                return Ok(json!({ "added": note.id }));
            }
            let note = create!(Note {
                user_id: user.id,
                body: format!("suggested: {}", new.body)
            })
            .await?;
            request.mark_as_suggested();

            Ok(json!({ "suggested": note.id }))
        })
    }
}

/// The agents of a server the tests' application trusts, at `/agents/mcp`. Who calls is named in `X-Agent`, as
/// `user;principal;session;access`, with an empty session for none and `r` or `rw` for the access. A request with
/// `X-Signed` must send it with exactly the body, as a signature over the body as it came would, and one with
/// `X-Typed` must reach the check with exactly the `Content-Type`s it lists. The user called Broken makes the check
/// fail with a `401`; Quiet's agents get no word on a closed tool.
pub struct Agents;

impl McpEntrance for Agents {
    type Holder = User;

    const NAME: &'static str = "agents";
    const LIMIT: Limit = Limit::per_minute(4);

    fn tools() -> Vec<Arc<dyn Tool<User>>> {
        vec![
            Arc::new(ListNotes),
            Arc::new(AddNote),
            Arc::new(SuggestNote),
            Arc::new(CountUsers),
        ]
    }

    async fn caller(request: &Request) -> laravel::Result<Option<Caller<User>>> {
        let Some([name, principal, session, access]) = request
            .header("x-agent")
            .map(|agent| agent.split(';').collect::<Vec<_>>())
            .and_then(|parts| <[&str; 4]>::try_from(parts).ok())
        else {
            return Ok(None);
        };
        if name == "Broken" {
            return Err(laravel::abort_with(401, "The check itself broke."));
        }
        let body = request.content().map_or(&[][..], |body| body.as_ref());
        if request
            .header("x-signed")
            .is_some_and(|signed| signed.as_bytes() != body)
        {
            return Ok(None);
        }
        let types: Vec<_> = request.headers().get_all("content-type").iter().collect();
        if request
            .header("x-typed")
            .is_some_and(|typed| types != typed.split(", ").collect::<Vec<_>>())
        {
            return Ok(None);
        }
        let Some(user) = User::query().filter(User::name.eq(name)).first().await? else {
            return Ok(None);
        };
        let mut agent = Agent::new(principal);
        if !session.is_empty() {
            agent = agent.in_session(session);
        }
        let access = if access == "rw" {
            Access::ReadWrite
        } else {
            Access::Read
        };

        Ok(Some(Caller::new(user, agent, access)))
    }

    fn closed(holder: &User, area: Area) -> Option<String> {
        (holder.name != "Quiet").then(|| format!("{area:?} isn't open to agents. Switch it on under Settings."))
    }
}

/// An entrance in a hurry, at `/hasty/mcp`: callers as for [`Agents`], a time limit of a second, and a tool that takes
/// longer. A request with `X-Check: slow` makes the check itself take longer.
pub struct Hasty;

impl McpEntrance for Hasty {
    type Holder = User;

    const NAME: &'static str = "hasty";
    const TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(1);

    fn tools() -> Vec<Arc<dyn Tool<User>>> {
        vec![Arc::new(AddSlowly)]
    }

    async fn caller(request: &Request) -> laravel::Result<Option<Caller<User>>> {
        if request.header("x-check") == Some("slow") {
            laravel::task::sleep(5.seconds()).await;
        }

        Agents::caller(request).await
    }
}

/// An entrance with bugs, at `/faulty/mcp`: callers as for [`Agents`], the usual time limit, so that a slow machine
/// doesn't answer for a panic, and tools that panic. A request with `X-Check: panic` makes the check itself panic.
pub struct Faulty;

impl McpEntrance for Faulty {
    type Holder = User;

    const NAME: &'static str = "faulty";

    fn tools() -> Vec<Arc<dyn Tool<User>>> {
        vec![Arc::new(Panics), Arc::new(AddThenPanic)]
    }

    async fn caller(request: &Request) -> laravel::Result<Option<Caller<User>>> {
        assert_ne!(request.header("x-check"), Some("panic"), "the check broke");

        Agents::caller(request).await
    }
}

/// Adds a note and then takes five seconds, longer than [`Hasty`] waits.
pub struct AddSlowly;

impl Tool<User> for AddSlowly {
    fn name(&self) -> &'static str {
        "notes_add_slowly"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &User) -> String {
        "Adds a note, slowly.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        schema::<NewNote>()
    }

    fn call<'a>(&'a self, user: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let new: NewNote = laravel_rust_mcp_access::arguments(arguments).await?;
            let note = create!(Note {
                user_id: user.id,
                body: new.body
            })
            .await?;
            laravel::task::sleep(5.seconds()).await;

            Ok(json!({ "added": note.id }))
        })
    }
}

/// Adds a note and then panics, as a tool with a bug does after it has written.
pub struct AddThenPanic;

impl Tool<User> for AddThenPanic {
    fn name(&self) -> &'static str {
        "notes_add_then_panic"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &User) -> String {
        "Adds a note, then breaks.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        schema::<NewNote>()
    }

    fn call<'a>(&'a self, user: &'a User, arguments: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let new: NewNote = laravel_rust_mcp_access::arguments(arguments).await?;
            create!(Note {
                user_id: user.id,
                body: new.body
            })
            .await?;
            panic!("the tool broke after writing")
        })
    }
}

/// Panics, as a tool with a bug does.
pub struct Panics;

impl Tool<User> for Panics {
    fn name(&self) -> &'static str {
        "notes_panic"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Panics.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        no_arguments()
    }

    fn call<'a>(&'a self, _: &'a User, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { panic!("the tool broke") })
    }
}

pub struct CountUsers;

impl Tool<User> for CountUsers {
    fn name(&self) -> &'static str {
        "admin_users_count"
    }

    fn area(&self) -> Area {
        Area::Admin
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Counts the users.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        no_arguments()
    }

    fn call<'a>(&'a self, _: &'a User, _: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { Ok(json!({ "users": User::query().count().await? })) })
    }
}

/// Answers with its request as `{:?}` shows it, such as in a log line, and whom it came from.
pub struct ShowRequest;

impl Tool<User> for ShowRequest {
    fn name(&self) -> &'static str {
        "admin_request_shown"
    }

    fn area(&self) -> Area {
        Area::Admin
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &User) -> String {
        "Shows the request.".to_owned()
    }

    fn input_schema(&self) -> Map<String, Value> {
        no_arguments()
    }

    fn call<'a>(&'a self, _: &'a User, _: Value, request: &'a McpRequest) -> Called<'a> {
        let from = match request.called_by() {
            CalledBy::Token(token) => format!("the token {}", token.name),
            CalledBy::Agent(agent) => format!("an agent for {}", agent.principal()),
        };
        Box::pin(async move { Ok(json!({ "request": format!("{request:?}"), "from": from })) })
    }

    fn is_switched_on(&self) -> SwitchedOn<'_> {
        Box::pin(laravel::feature::active(request_shown))
    }
}

/// The switch of a package that brings [`ShowRequest`], as another package's tool would have.
#[laravel::feature::flag(name = "request-shown")]
pub fn request_shown() -> bool {
    true
}

#[cfg(feature = "ui")]
pub struct Pages;

#[cfg(feature = "ui")]
impl inertia::Middleware for Pages {
    fn root_view(&self, page: &inertia::RootPage<'_>) -> laravel::Result<Html> {
        Ok(Html::raw(format!(
            "<html><head>{}</head><body>{}</body></html>",
            page.head(),
            page.body()
        )))
    }
}

/// What [`Overseers`] answer to a change that opens something without the confirmation.
pub const CONFIRM_FIRST: &str = "Confirm your password first.";

/// Who looks after MCP in the tests: an administrator sees everyone but the user called Root, and revokes the tokens of
/// everyone but another administrator; anyone else active sees and revokes only their own. Only an administrator
/// switches MCP, and the one called Cautious opens something only with the header `X-Confirmed`, as another session's
/// password confirmed a moment ago.
#[derive(Default)]
pub struct Overseers {
    /// The kinds of holders they say they know, `None` unless a test names some. They only ever describe users.
    pub kinds: Option<&'static [&'static str]>,
}

impl McpAdministration for Overseers {
    type Admin = User;

    fn may_oversee(&self, admin: &User) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(admin.is_active))
    }

    fn may_switch(&self, admin: &User) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(admin.is_admin))
    }

    fn confirm_opening(
        &self,
        admin: &User,
        request: &Request,
    ) -> impl Future<Output = laravel::Result<Option<Response>>> + Send {
        let answer = || -> laravel::Result<Option<Response>> {
            if admin.name != "Cautious" || request.header("x-confirmed").is_some() {
                return Ok(None);
            }
            if request.wants_json() {
                let message = Json(json!({ "message": CONFIRM_FIRST }));
                return Ok(Some((StatusCode::LOCKED, message).into_response()));
            }
            invalid!(password => CONFIRM_FIRST)
        };

        std::future::ready(answer())
    }

    fn visible(&self, admin: &User) -> impl Future<Output = laravel::Result<Visible>> + Send {
        let visible = if admin.is_admin {
            let root = User::query().filter(User::name.eq("Root")).select_column(User::id);
            Visible::Except(vec![HolderIds::new(USER, root)])
        } else {
            Visible::Only(vec![Holder::new(USER, admin.id)])
        };

        std::future::ready(Ok(visible))
    }

    async fn describe(
        &self,
        admin: &User,
        holders: Vec<Holder>,
        _: Asking,
    ) -> laravel::Result<HashMap<Holder, Described>> {
        let ids: Vec<i64> = holders
            .iter()
            .filter(|holder| holder.kind == USER)
            .map(|holder| holder.id)
            .collect();
        let users = User::query().filter(User::id.is_in(ids)).get().await?;

        Ok(users
            .into_iter()
            .filter(|user| user.id == admin.id || (admin.is_admin && user.name != "Root"))
            .map(|user| {
                let described = Described {
                    name: user.name.clone(),
                    href: admin.is_admin.then(|| format!("/users/{}", user.id)),
                    may_revoke: user.id == admin.id || !user.is_admin,
                };
                (Holder::new(USER, user.id), described)
            })
            .collect())
    }

    fn holder_kinds(&self) -> Option<Vec<&'static str>> {
        self.kinds.map(<[_]>::to_vec)
    }

    fn may_name_without_tokens(&self, admin: &User, _: &Holder) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(admin.is_admin))
    }

    /// Notes what was revoked in the log, and fails after that for the administrator called Unlogged.
    async fn revoked(&self, admin: &User, holder: &Holder, revoked: Revoked) -> laravel::Result<()> {
        let holder = User::query().find_or_fail(holder.id).await?;
        let what = match revoked {
            Revoked::Token(name) => json!({ "name": name }),
            Revoked::All(count) => json!({ "count": count }),
            _ => json!({}),
        };
        record_from_browser(admin, &holder, "tokens_revoke", what).await?;

        if admin.name == "Unlogged" {
            return Err(laravel::Error::msg("the log is closed"));
        }
        Ok(())
    }
}

pub fn configure() -> ApplicationBuilder {
    configure_with(|provider| provider.administered_by(Overseers::default()))
}

/// The API tokens as the tests' application has them: the areas and writing as abilities, and a small limit, so that a
/// test reaches it in a few tokens.
pub fn api_tokens() -> ApiTokensServiceProvider {
    ApiTokensServiceProvider::new::<User>()
        .prefix("cm")
        .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>()))
        .max_tokens_per_holder(3)
}

/// The test application, with the provider as `answer` leaves it: such as without any answers for the token pages.
pub fn configure_with(
    answer: fn(McpAccessServiceProvider<User>) -> McpAccessServiceProvider<User>,
) -> ApplicationBuilder {
    configure_tokens(answer, api_tokens())
}

/// The test application with the API tokens as `tokens` has them: such as with fewer lookups at once.
pub fn configure_tokens(
    answer: fn(McpAccessServiceProvider<User>) -> McpAccessServiceProvider<User>,
    tokens: ApiTokensServiceProvider,
) -> ApplicationBuilder {
    configure_without_database(answer, tokens).refresh_database()
}

/// The test application of [`configure_tokens`] on the database `DATABASE_URL` names as it is, without a test's own
/// copy and transaction.
pub fn configure_without_database(
    answer: fn(McpAccessServiceProvider<User>) -> McpAccessServiceProvider<User>,
    tokens: ApiTokensServiceProvider,
) -> ApplicationBuilder {
    configure_with_tools(answer, tokens, usual_tools)
}

/// The test application of [`configure_without_database`] with `tools` in place of the usual ones.
pub fn configure_with_tools(
    answer: fn(McpAccessServiceProvider<User>) -> McpAccessServiceProvider<User>,
    tokens: ApiTokensServiceProvider,
    tools: fn() -> Vec<Arc<dyn Tool<User>>>,
) -> ApplicationBuilder {
    configure_within(answer, tokens, tools, None)
}

/// The tools of the test application, unless a test names others.
pub fn usual_tools() -> Vec<Arc<dyn Tool<User>>> {
    vec![
        Arc::new(ListNotes),
        Arc::new(AddNote),
        Arc::new(CountUsers),
        Arc::new(ShowRequest),
    ]
}

/// The test application of [`configure_with_tools`], whose MCP requests time out as `timeout` says, if given, instead
/// of after the framework's 30 seconds.
pub fn configure_within(
    answer: fn(McpAccessServiceProvider<User>) -> McpAccessServiceProvider<User>,
    tokens: ApiTokensServiceProvider,
    tools: fn() -> Vec<Arc<dyn Tool<User>>>,
    timeout: Option<Timeout>,
) -> ApplicationBuilder {
    Application::configure()
        // Not the crate's own directory, whose `lang` the application would read as its own: the German texts must come
        // from the package.
        .for_testing(concat!(env!("CARGO_MANIFEST_DIR"), "/tests"))
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_providers(move |providers| {
            providers.add(tokens);
            providers.add(answer(
                McpAccessServiceProvider::new(tools())
                    .entrance::<Agents>()
                    .entrance::<Hasty>()
                    .entrance::<Faulty>()
                    .entrance::<Racers>(),
            ));
            #[cfg(feature = "ui")]
            providers.add(laravel_rust_wayfinder::WayfinderServiceProvider::new());
        })
        .with_routing(|routing, _| {
            routing
                .api(|route| {
                    laravel_rust_mcp_access::routes::<User>(route);
                    laravel_rust_mcp_access::entrance_routes::<Agents>(route, "/agents/mcp");
                    laravel_rust_mcp_access::entrance_routes::<Hasty>(route, "/hasty/mcp");
                    laravel_rust_mcp_access::entrance_routes::<Faulty>(route, "/faulty/mcp");
                    laravel_rust_mcp_access::entrance_routes::<Racers>(route, "/racers/mcp");
                })
                .api_prefix("");
            routing.web(|route| {
                route.prefix("/admin").group(laravel_rust_mcp_access::settings_routes);
                route.prefix("/oversight").group(laravel_rust_mcp_access::admin_routes);
            });
        })
        .with_middleware(move |middleware, _| {
            if let Some(timeout) = timeout {
                middleware.api(|api| {
                    api.append(timeout);
                });
            }
            #[cfg(feature = "ui")]
            middleware.web(|web| {
                web.append(inertia::middleware(Pages));
            });
        })
        .with_envs([
            ("DB_CONNECTION", "postgres"),
            // Rate limits count in each test's own database.
            ("CACHE_STORE", "database"),
            ("MAIL_MAILER", "log"),
            ("SESSION_DRIVER", "memory"),
        ])
}

pub fn create() -> Application {
    configure().create()
}

/// The tools of the entrance at `/racers/mcp`, as a test binary sets them before its application starts: none unless
/// it does.
pub static RACERS_TOOLS: std::sync::OnceLock<ToolSet> = std::sync::OnceLock::new();

/// The tools of an entrance or `/mcp`, as a function that makes them.
pub type ToolSet = fn() -> Vec<Arc<dyn Tool<User>>>;

/// An entrance whose tools a test binary chooses, at `/racers/mcp`: callers as for [`Agents`], and a limit no race
/// reaches.
pub struct Racers;

impl McpEntrance for Racers {
    type Holder = User;

    const NAME: &'static str = "racers";
    const LIMIT: Limit = Limit::per_minute(1000);

    fn tools() -> Vec<Arc<dyn Tool<User>>> {
        RACERS_TOOLS.get().map_or_else(Vec::new, |tools| tools())
    }

    async fn caller(request: &Request) -> laravel::Result<Option<Caller<User>>> {
        Agents::caller(request).await
    }
}
