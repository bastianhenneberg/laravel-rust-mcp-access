//! `GET /mcp/tokens`, everyone's tokens as the person asking may see them; `DELETE /mcp/tokens/{api_token}` and
//! `DELETE /mcp/holders/{kind}/{id}/tokens`, revoking one token or every token of a holder.
//!
//! The list keeps its state in the URL, read with [`TokenFilter`], so a stale bookmark such as `?sort=bogus` falls
//! back to the default, and ends its order with the id, so rows keep their page.

use std::collections::{BTreeSet, HashMap};

use laravel::db::{self, Condition};
#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use super::listing::{Direction, Pages};
use laravel_rust_api_tokens::ApiToken;

use super::{Administration, Asking, Described, Holder, Revoked, Visible};
use crate::area::Areas;
use crate::{CONNECTED_WITHIN_MINUTES, ListedToken, last_clients_of};

const PER_PAGE: u64 = 25;

/// How a token stands, as the list filters by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpTokenStatus"))]
#[serde(rename_all = "snake_case")]
pub enum TokenStatus {
    /// Used within the last ten minutes: MCP over HTTP keeps no connection open.
    Connected,
    /// Working, but not used that recently.
    Idle,
    /// Its time ran out.
    Expired,
}

impl TokenStatus {
    /// Every status, in the order a filter offers them.
    pub const ALL: &'static [TokenStatus] = &[TokenStatus::Connected, TokenStatus::Idle, TokenStatus::Expired];
}

/// What the list of tokens sorts by, as `sort` in the URL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpTokenSort"))]
#[serde(rename_all = "snake_case")]
pub enum TokenSort {
    /// When it was used last, never used ones at the end.
    #[default]
    LastUsed,
    /// Its name.
    Name,
    /// When it was made.
    Created,
}

/// What the list of tokens is narrowed to and sorted by, as the URL's query asks.
#[laravel::query]
#[derive(Debug, Default)]
pub struct TokenFilter {
    /// Only the tokens of this holder, such as `user:5`, see [`Holder`].
    #[validate(max_length(64))]
    pub holder: Option<String>,
    /// Only tokens that stand so.
    pub status: Option<TokenStatus>,
    /// What to sort by, by default when each was used last.
    pub sort: Option<TokenSort>,
    /// Which way, by default the natural one of `sort`.
    pub direction: Option<Direction>,
    /// The page, from 1.
    #[validate(min_value(1))]
    pub page: Option<u64>,
}

impl TokenFilter {
    /// The holder asked for, if `holder` names one.
    #[must_use]
    pub fn holder(&self) -> Option<Holder> {
        self.holder.as_deref().and_then(|holder| holder.parse().ok())
    }

    /// The sorting asked for, by default the tokens used last first.
    #[must_use]
    pub fn sorting(&self) -> (TokenSort, Direction) {
        let sort = self.sort.unwrap_or_default();
        let natural = match sort {
            TokenSort::Name => Direction::Asc,
            TokenSort::LastUsed | TokenSort::Created => Direction::Desc,
        };

        (sort, self.direction.unwrap_or(natural))
    }
}

/// The tokens `visible` keeps, filtered, sorted and paged as `filter` asks, 25 to a page: what the page lists, for
/// the application's own uses such as an MCP tool.
///
/// # Errors
///
/// When the database fails.
pub async fn list(visible: Visible, filter: &TokenFilter) -> laravel::Result<Paginator<ApiToken>> {
    within(visible.condition(), filter).await
}

/// The tokens `visible` keeps, filtered and sorted as asked; never used ones stay at the end when sorted by use.
async fn within(visible: Condition, filter: &TokenFilter) -> laravel::Result<Paginator<ApiToken>> {
    let now = laravel::now().timestamp();
    let recently = laravel::now().minus(CONNECTED_WITHIN_MINUTES.minutes()).timestamp();
    let working = ApiToken::expires_at.gt(now);

    let mut query = ApiToken::query().filter(visible);
    if let Some(holder) = filter.holder() {
        query = query.filter(ApiToken::holder_type.eq(holder.kind) & ApiToken::holder_id.eq(holder.id));
    }
    query = match filter.status {
        Some(TokenStatus::Connected) => query.filter(working & ApiToken::last_used_at.ge(recently)),
        Some(TokenStatus::Idle) => {
            query.filter(working & (ApiToken::last_used_at.is_null() | ApiToken::last_used_at.lt(recently)))
        }
        Some(TokenStatus::Expired) => query.filter(ApiToken::expires_at.le(now)),
        None => query,
    };

    let (sort, direction) = filter.sorting();
    query = match sort {
        TokenSort::LastUsed => query
            .order_by(db::raw!("last_used_at is null"))
            .order_by(direction.order(ApiToken::last_used_at)),
        TokenSort::Name => query.order_by(direction.order(ApiToken::name)),
        TokenSort::Created => query.order_by(direction.order(ApiToken::created_at)),
    };

    query
        .order_by(direction.order(ApiToken::id))
        .paginate(PER_PAGE)
        .page(filter.page)
        .await
}

/// Someone a filter may pick, by the name the person asking may read.
#[derive(Serialize)]
pub(crate) struct Choice<Id> {
    pub(crate) id: Id,
    pub(crate) name: String,
}

impl Choice<Holder> {
    /// `holder` by its name, marked with its kind when it isn't a user, as a select shows only text.
    pub(crate) fn holder(administration: &Administration, holder: Holder, name: &str) -> Self {
        let name = match administration.0.kind_label(&holder.kind) {
            Some(kind) => format!("{name} ({kind})"),
            None => name.to_owned(),
        };

        Self { id: holder, name }
    }
}

#[derive(Serialize)]
struct Asked {
    holder: Option<Holder>,
    status: Option<TokenStatus>,
    sort: TokenSort,
    direction: Direction,
}

/// The list, as the page and a JSON client get it.
#[derive(Serialize)]
struct Listed {
    tokens: Vec<ListedToken>,
    pages: Pages,
    query: Asked,
    /// Everyone the person asking may see who holds a token, and the one filtered by.
    holders: Vec<Choice<Holder>>,
    statuses: &'static [TokenStatus],
    /// Where to revoke every token of the holder filtered by, if the person asking may.
    revoke_all: Option<String>,
    holder_name: Option<String>,
    log: String,
}

/// The list, with a filter on holder and status: the page `vendor/mcp-access/Tokens`, or JSON.
///
/// # Errors
///
/// `404` for a page beyond the last.
pub async fn index(Query(filter): Query<TokenFilter>, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let visible = administration.0.visible(&request).await?.condition();
    let (pages, found) = Pages::of(within(visible.clone(), &filter).await?)?;

    let with_tokens: BTreeSet<Holder> = db::table("api_tokens")
        .select(["holder_type", "holder_id"])
        .distinct()
        .filter(visible)
        .get::<(String, i64)>()
        .await?
        .into_iter()
        .map(|(kind, id)| Holder::new(kind, id))
        .collect();
    let chosen = filter.holder();
    // Who is on this page and in the filter, asked about at once...
    let mut asked: BTreeSet<Holder> = with_tokens.clone();
    asked.extend(
        found
            .iter()
            .map(|token| Holder::new(&token.holder_type, token.holder_id)),
    );
    asked.extend(chosen.clone());
    let described = administration
        .0
        .describe(&request, asked.into_iter().collect(), Asking::Revoking)
        .await?;

    let areas = laravel::resolve::<Areas>().await?;
    let mut clients = last_clients_of(&found).await?;
    let mut tokens = Vec::new();
    for token in found {
        let holder = Holder::new(&token.holder_type, token.holder_id);
        let Some(owner) = described.get(&holder) else {
            continue;
        };
        let revoke = route!(destroy, &token)?;
        let client = clients.remove(&token.id);
        let listed = ListedToken::listed(token, client, &areas, revoke).held_by(
            owner.name.clone(),
            owner.href.clone(),
            administration.0.kind_label(&holder.kind),
        );
        tokens.push(if owner.may_revoke { listed } else { listed.locked() });
    }

    let chosen = match chosen {
        Some(holder) if named(&administration, &request, &described, &with_tokens, &holder).await? => Some(holder),
        _ => None,
    };
    let mut holders: Vec<Choice<Holder>> = with_tokens
        .iter()
        .chain(chosen.iter())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|holder| {
            let owner = described.get(holder)?;
            Some(Choice::holder(&administration, holder.clone(), &owner.name))
        })
        .collect();
    holders.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.id.kind.cmp(&b.id.kind))
            .then(a.id.id.cmp(&b.id.id))
    });
    let (sort, direction) = filter.sorting();
    let owner = chosen
        .as_ref()
        .and_then(|holder| described.get(holder).map(|owner| (holder, owner)));
    let revoke_all = match owner {
        Some((holder, owner)) if owner.may_revoke => Some(route!(revoke_all, holder.kind.as_str(), holder.id)?),
        _ => None,
    };

    let listed = Listed {
        tokens,
        pages,
        query: Asked {
            holder: filter.holder(),
            status: filter.status,
            sort,
            direction,
        },
        holders,
        statuses: TokenStatus::ALL,
        revoke_all,
        holder_name: owner.map(|(_, owner)| owner.name.clone()),
        log: route!(super::actions::index)?,
    };

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return Ok(inertia::render("vendor/mcp-access/Tokens", listed).into_response());
    }

    Ok(Json(listed).into_response())
}

/// Whether the person asking may learn the name of `holder`, which a filter asks for: if they may see it at all, and
/// it holds a token or the application lets them know of it anyway. Otherwise counting through the ids would list
/// every account's name to someone who only looks after MCP.
async fn named(
    administration: &Administration,
    request: &Request,
    described: &HashMap<Holder, Described>,
    with_tokens: &BTreeSet<Holder>,
    holder: &Holder,
) -> laravel::Result<bool> {
    if !described.contains_key(holder) {
        return Ok(false);
    }

    Ok(with_tokens.contains(holder) || administration.0.may_name_without_tokens(request, holder).await?)
}

/// The holder `holder` names, if the person asking may revoke its tokens: `404` for one they may not learn of, `403`
/// for one they may see but not change.
async fn revocable(administration: &Administration, request: &Request, holder: Holder) -> laravel::Result<Holder> {
    let described = administration
        .0
        .describe(request, vec![holder.clone()], Asking::Revoking)
        .await?;
    let owner = described.get(&holder).or_abort(404)?;
    laravel::abort_unless(owner.may_revoke, 403)?;

    Ok(holder)
}

/// `DELETE /mcp/tokens/{api_token}`: the token stops working at once.
///
/// # Errors
///
/// `404` for a token whose holder the person asking may not learn of, `403` for one whose tokens they may not
/// revoke.
pub async fn destroy(token: ApiToken, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let holder = revocable(
        &administration,
        &request,
        Holder::new(&token.holder_type, token.holder_id),
    )
    .await?;

    let name = token.name.clone();
    token.revoke().await?;
    administration
        .0
        .revoked(&request, &holder, Revoked::Token(name))
        .await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return back_with_toast("mcp-access.tokens.revoked", None);
    }

    Ok(laravel::http::NoContent.into_response())
}

/// `DELETE /mcp/holders/{kind}/{id}/tokens`: every token of the holder stops working at once.
///
/// # Errors
///
/// `404` for a holder the person asking may not learn of, `403` for one whose tokens they may not revoke.
pub async fn revoke_all(Params((kind, id)): Params<(String, i64)>, request: Request) -> laravel::Result<Response> {
    let administration = laravel::resolve::<Administration>().await?;
    let holder = revocable(&administration, &request, Holder::new(kind, id)).await?;

    let count = ApiToken::query()
        .filter(ApiToken::holder_type.eq(holder.kind.clone()) & ApiToken::holder_id.eq(holder.id))
        .delete()
        .await?;
    administration.0.revoked(&request, &holder, Revoked::All(count)).await?;

    #[cfg(feature = "ui")]
    if !request.wants_json() {
        return back_with_toast("mcp-access.tokens.revoked_all", Some(count));
    }

    Ok(laravel::http::NoContent.into_response())
}

/// Back where the revoking began, with a toast saying what happened.
#[cfg(feature = "ui")]
fn back_with_toast(message: &'static str, count: Option<u64>) -> laravel::Result<Response> {
    inertia::flash(
        "toast",
        crate::ui::Toast {
            r#type: "success",
            message,
            replace: count.map(|count| crate::ui::Count { count }),
        },
    )?;

    Ok(Redirect::back().into_response())
}

#[cfg(test)]
mod tests {
    use super::Holder;
    use crate::InvalidHolder;

    #[test]
    fn a_holder_reads_and_writes_as_kind_and_id() {
        let holder: Holder = "service_account:5".parse().expect("a holder");

        assert_eq!(holder, Holder::new("service_account", 5));
        assert_eq!(holder.to_string(), "service_account:5");
        assert_eq!("user".parse::<Holder>(), Err(InvalidHolder));
        assert_eq!("user:five".parse::<Holder>(), Err(InvalidHolder));
    }
}
