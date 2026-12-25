//! `GET /mcp/actions`, the log of everyone the person asking may see, filtered as [`ActionFilter`] reads the URL.

use std::collections::{BTreeSet, HashMap};

use laravel::db::{self, Condition, col};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::listing::{self, Direction, PageLinks};
use super::tokens::{Choice, HolderKey};
use super::{Administration, Asking, Holder, Visible, WritingTools};
use crate::{McpAction, Origin, Outcome};
use laravel_rust_api_tokens::ApiToken;

const PER_PAGE: u64 = 50;

/// What the log sorts by: only the time, which its indexes cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpActionSort"))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ActionSort {
    /// When it happened.
    #[default]
    Created,
}

/// What the log is narrowed to and sorted by, as the URL's query asks.
#[laravel::query]
#[derive(Debug, Default)]
pub struct ActionFilter {
    /// Only the entries of this holder, such as `user:5`, see [`Holder`].
    #[validate(max_length(64))]
    pub holder: Option<String>,
    /// Only the entries of this token.
    pub token: Option<i64>,
    /// Only the calls of this tool.
    #[validate(max_length(255))]
    pub tool: Option<String>,
    /// Only the entries that ended so.
    pub outcome: Option<Outcome>,
    /// Only the entries from this day on.
    pub from: Option<Date>,
    /// Only the entries up to this day, the whole day included.
    pub to: Option<Date>,
    /// What to sort by: the time.
    pub sort: Option<ActionSort>,
    /// Which way, by default the newest first.
    pub direction: Option<Direction>,
    /// The page, from 1.
    #[validate(min_value(1))]
    pub page: Option<u64>,
}

impl ActionFilter {
    /// The holder asked for, if `holder` names one.
    #[must_use]
    pub fn holder(&self) -> Option<Holder> {
        self.holder.as_deref().and_then(|holder| holder.parse().ok())
    }

    /// The tool asked for; none when its name holds a control character, which no tool's does and the database
    /// would refuse.
    #[must_use]
    pub fn tool(&self) -> Option<&str> {
        self.tool.as_deref().filter(|tool| !tool.chars().any(char::is_control))
    }

    /// The sorting asked for, by default the newest first.
    #[must_use]
    pub fn sorting(&self) -> (ActionSort, Direction) {
        (self.sort.unwrap_or_default(), self.direction.unwrap_or(Direction::Desc))
    }
}

/// The log entries `visible` keeps, filtered, sorted and paged as `filter` asks, 50 to a page: what the page lists,
/// for the application's own uses such as an MCP tool.
///
/// # Errors
///
/// When the database fails.
pub async fn list(visible: Visible, filter: &ActionFilter) -> laravel::Result<Paginator<McpAction>> {
    within(visible.condition(), filter).await
}

/// The log entries `visible` keeps, filtered as asked, newest first unless asked otherwise.
async fn within(visible: Condition, filter: &ActionFilter) -> laravel::Result<Paginator<McpAction>> {
    let mut query = McpAction::query().filter(visible);
    if let Some(holder) = filter.holder() {
        query = query.filter(McpAction::holder_type.eq(holder.kind) & McpAction::holder_id.eq(holder.id));
    }
    if let Some(token) = filter.token {
        query = query.filter(McpAction::token_id.eq(token));
    }
    if let Some(tool) = filter.tool() {
        query = query.filter(McpAction::tool.eq(tool));
    }
    if let Some(outcome) = filter.outcome {
        query = query.filter(McpAction::outcome.eq(outcome));
    }
    // A day beyond the last moment a timestamp holds: nothing happened from then on, and everything up to then.
    if let Some(from) = filter.from {
        query = match listing::start_of(from) {
            Some(start) => query.filter(McpAction::created_at.ge(start)),
            None => query.filter(db::any(Vec::<Condition>::new())),
        };
    }
    if let Some(end) = filter.to.and_then(listing::end_of) {
        query = query.filter(McpAction::created_at.lt(end));
    }

    let (ActionSort::Created, direction) = filter.sorting();

    query
        .order_by(direction.order(McpAction::created_at))
        .order_by(direction.order(McpAction::id))
        .paginate(PER_PAGE)
        .page(filter.page)
        .await
}

/// An entry of the log as a page lists it: who did what with which token, and how it ended.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpActionEntry"))]
pub struct ListedAction {
    id: i64,
    #[cfg_attr(feature = "typescript", ts(as = "String"))]
    created_at: Timestamp,
    /// Whose token it was, by the name they had then.
    holder: String,
    /// Where to see them, while they are still there and whoever looks may.
    holder_href: Option<String>,
    /// What the holder is, when it isn't a user, such as a service account.
    holder_kind: Option<String>,
    /// Done in the browser rather than through a token.
    via_browser: bool,
    /// Who did it in the browser.
    by: Option<String>,
    /// The token it came with, by the name it had then; empty for one made in the browser or by an agent.
    token: String,
    /// Whom the agent acted for, when an agent did it through an entrance of the application.
    agent: Option<String>,
    /// The agent's session, if it named one.
    session: Option<String>,
    tool: String,
    arguments: Value,
    outcome: Outcome,
}

impl ListedAction {
    /// `action` as its own holder sees it, such as on their profile.
    #[must_use]
    pub fn own(action: McpAction) -> Self {
        Self::with(action, None, None, &HashMap::new())
    }

    /// `action`, with where to see its holder and what kind it is, and who made it in the browser by the names the
    /// person asking may read; a holder not among `by` by the name stored with the entry.
    fn with(
        action: McpAction,
        holder_href: Option<String>,
        holder_kind: Option<String>,
        by: &HashMap<Holder, String>,
    ) -> Self {
        let (mut agent, mut session) = (None, None);
        let (via_browser, by, token) = match action.origin() {
            Origin::Token { name, .. } => (false, None, name),
            Origin::Browser { by: holder, name } => {
                (true, Some(by.get(&holder).cloned().unwrap_or(name)), String::new())
            }
            Origin::Agent {
                principal,
                session: in_session,
            } => {
                (agent, session) = (Some(principal), in_session);
                (false, None, String::new())
            }
            Origin::Unrecorded => (true, None, String::new()),
        };

        Self {
            id: action.id,
            created_at: action.created_at,
            holder: action.holder_name,
            holder_href,
            holder_kind,
            via_browser,
            by,
            token,
            agent,
            session,
            tool: action.tool,
            arguments: action.arguments.0,
            outcome: action.outcome,
        }
    }
}

/// What the log is narrowed to and sorted by.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpActionQuery"))]
struct Asked {
    holder: Option<HolderKey>,
    token: Option<i64>,
    tool: Option<String>,
    outcome: Option<Outcome>,
    /// The first day, such as `2026-12-01`.
    #[cfg_attr(feature = "typescript", ts(as = "Option<String>"))]
    from: Option<Date>,
    /// The last day, the whole day included.
    #[cfg_attr(feature = "typescript", ts(as = "Option<String>"))]
    to: Option<Date>,
    sort: ActionSort,
    direction: Direction,
}

/// The log, as the page and a JSON client get it.
#[derive(Serialize)]
#[cfg_attr(
    feature = "ui",
    derive(laravel_rust_wayfinder::Page),
    page("vendor/mcp-access/Actions")
)]
struct Listed {
    /// The entries on this page, newest first unless asked otherwise.
    actions: Vec<ListedAction>,
    pages: PageLinks,
    /// What the log is narrowed to and sorted by.
    query: Asked,
    /// Everyone in the log the person asking may see, by the name they had last, gone accounts included.
    holders: Vec<Choice<HolderKey>>,
    /// The tokens the holder filtered by still has.
    tokens: Vec<Choice<i64>>,
    /// The tools the log may be narrowed to: those that write.
    tools: Vec<&'static str>,
    /// The outcomes the log may be narrowed to.
    outcomes: &'static [Outcome],
    /// Where the list of tokens is.
    token_list: String,
}

/// The log, with filters on holder, token, tool, outcome and days: the page `vendor/mcp-access/Actions`, or JSON.
///
/// # Errors
///
/// `404` for a page beyond the last.
pub async fn index(Query(filter): Query<ActionFilter>, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let visible = administration.0.visible(&request).await?.condition();
    let (pages, found) = PageLinks::of(within(visible.clone(), &filter).await?)?;

    let actions = listed(&administration, &request, found).await?;

    let holders = holder_choices(&administration, visible.clone()).await?;
    let tokens = match filter.holder() {
        Some(holder) => token_choices(visible, &holder).await?,
        None => Vec::new(),
    };
    let tools = laravel::resolve::<WritingTools>().await?.0.clone();
    let (sort, direction) = filter.sorting();

    let listed = Listed {
        actions,
        pages,
        query: Asked {
            holder: filter.holder().map(HolderKey),
            token: filter.token,
            tool: filter.tool().map(str::to_owned),
            outcome: filter.outcome,
            from: filter.from,
            to: filter.to,
            sort,
            direction,
        },
        holders,
        tokens,
        tools,
        outcomes: Outcome::ALL,
        token_list: route!(super::tokens::index)?,
    };

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return Ok(listed.render().into_response());
    }

    Ok(Json(listed).into_response())
}

/// The entries of a page as it lists them: with a link to the holder while they are still there, and who acted in the
/// browser, asked about at once.
async fn listed(
    administration: &Administration,
    request: &Request,
    found: Vec<McpAction>,
) -> laravel::Result<Vec<ListedAction>> {
    // Only accounts still there have a page to link to.
    let present = administration
        .0
        .describe(
            request,
            found
                .iter()
                .map(|action| Holder::new(&action.holder_type, action.holder_id))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            Asking::Names,
        )
        .await?;
    let made_in_browser: Vec<Holder> = found
        .iter()
        .filter_map(|action| match action.origin() {
            Origin::Browser { by, .. } => Some(by),
            Origin::Token { .. } | Origin::Agent { .. } | Origin::Unrecorded => None,
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let by = if made_in_browser.is_empty() {
        HashMap::new()
    } else {
        administration.0.made_by(request, made_in_browser).await?
    };

    Ok(found
        .into_iter()
        .map(|action| {
            let holder = Holder::new(&action.holder_type, action.holder_id);
            let href = present.get(&holder).and_then(|owner| owner.href.clone());
            let kind = administration.0.kind_label(&holder.kind);
            ListedAction::with(action, href, kind, &by)
        })
        .collect())
}

/// Everyone in the log `visible` keeps, by the name of their latest entry.
async fn holder_choices(
    administration: &Administration,
    visible: db::Condition,
) -> laravel::Result<Vec<Choice<HolderKey>>> {
    let latest = db::table("mcp_actions")
        .select([col("id").max()])
        .filter(visible)
        .group_by(["holder_type", "holder_id"]);
    let rows: Vec<(String, i64, String)> = db::table("mcp_actions")
        .select(["holder_type", "holder_id", "holder_name"])
        .filter(col("id").is_in(latest))
        .get()
        .await?;

    let mut choices: Vec<Choice<HolderKey>> = rows
        .into_iter()
        .map(|(kind, id, name)| Choice::holder(administration, Holder::new(kind, id), &name))
        .collect();
    choices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));

    Ok(choices)
}

/// The tokens `holder` still has, by name, to narrow the log to one of them; none for a holder `visible` leaves out.
async fn token_choices(visible: db::Condition, holder: &Holder) -> laravel::Result<Vec<Choice<i64>>> {
    let tokens = ApiToken::query()
        .filter(visible)
        .filter(ApiToken::holder_type.eq(holder.kind.clone()) & ApiToken::holder_id.eq(holder.id))
        .order_by(ApiToken::name)
        .order_by(ApiToken::id)
        .get()
        .await?;

    Ok(tokens
        .into_iter()
        .map(|token| Choice {
            id: token.id,
            name: token.name,
        })
        .collect())
}
