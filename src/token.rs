use std::collections::HashMap;

use laravel::model::{model, row};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use laravel_rust_api_tokens::{Ability, ApiToken, NewAccessToken};
use serde::Serialize;
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::area::{Access, Areas, McpArea, McpHolder, WRITE, reachable};
use crate::settings::McpSettings;

/// The error under `areas` when a new token would reach none. Listed in [`MESSAGES`](crate::MESSAGES).
pub const AREAS_REQUIRED: &str = "Choose at least one area.";

/// The error under `areas` when a new token would reach an area its holder may not reach or grant, or one switched off.
/// Listed in [`MESSAGES`](crate::MESSAGES).
pub const AREA_CLOSED: &str = "You have no access to this area.";

/// The error under `access` when a new token would write, but its holder may not grant [`WRITE`]. Listed in
/// [`MESSAGES`](crate::MESSAGES).
pub const WRITE_CLOSED: &str = "You may only give a token read access.";

/// How recently a token must have been used to count as connected. MCP over HTTP keeps no connection open, so
/// "connected" means a client used it this recently.
pub const CONNECTED_WITHIN_MINUTES: i64 = 10;

/// The longest client name kept, in characters.
const LONGEST_CLIENT: usize = 255;

/// What a new token for MCP clients is to be.
#[derive(Debug)]
pub struct NewToken<A> {
    /// What its holder calls it, such as "Claude Code laptop".
    pub name: String,
    /// Whether it may change things.
    pub access: Access,
    /// The areas it reaches.
    pub areas: Vec<A>,
    /// How many days it works; without, as long as the API tokens' provider gives a token.
    pub expires_in_days: Option<u16>,
}

/// Issues `holder` an API token that MCP clients use within `new.areas`. Prove first that whoever asks is the holder,
/// such as with their password: a token opens the account to whatever holds it.
///
/// # Errors
///
/// [`AREAS_REQUIRED`] or [`AREA_CLOSED`] under `areas`, [`WRITE_CLOSED`] under `access`, and whatever issuing an API token fails with, such as a name
/// that is empty or too long, too many tokens, or a lifetime the application doesn't allow.
pub async fn issue<H: McpHolder>(holder: &H, new: NewToken<H::Area>) -> laravel::Result<NewAccessToken> {
    if new.areas.is_empty() {
        invalid!(areas => AREAS_REQUIRED);
    }
    let settings = McpSettings::current().await?;
    let mut abilities: Vec<_> = new.areas.iter().map(|area| area.ability()).collect();
    if new.access == Access::ReadWrite {
        abilities.push(WRITE);
    }
    let granted = holder.grantable(abilities.clone()).await?;
    let reachable = reachable(holder).await?;
    let refused = |ability: &Ability| !granted.iter().any(|granted| granted.name() == ability.name());
    if new
        .areas
        .iter()
        .any(|area| !reachable.contains(area) || refused(&area.ability()) || settings.closes_area(*area))
    {
        invalid!(areas => AREA_CLOSED);
    }
    if new.access == Access::ReadWrite && refused(&WRITE) {
        invalid!(access => WRITE_CLOSED);
    }

    let pending = holder.create_token(new.name).abilities(abilities);
    match new.expires_in_days {
        Some(days) => pending.expires_in_days(days).await,
        None => pending.await,
    }
}

/// Whether `holder`'s `token` reaches `area`: it has the area's ability, its holder may still
/// [reach](McpHolder::may_reach) the area, and, on the token a request came with, may still grant the ability.
///
/// # Errors
///
/// When [`McpHolder::may_reach`] fails.
pub async fn reaches<H: McpHolder>(holder: &H, token: &ApiToken, area: H::Area) -> laravel::Result<bool> {
    Ok(token.can(area.ability()) && holder.may_reach(area).await?)
}

/// How far `token` may act within its areas.
#[must_use]
pub fn access_of(token: &ApiToken) -> Access {
    if token.can(WRITE) {
        Access::ReadWrite
    } else {
        Access::Read
    }
}

/// Whether a client used `token` within the last [`CONNECTED_WITHIN_MINUTES`] and it still works.
#[must_use]
pub fn is_connected(token: &ApiToken) -> bool {
    let since = laravel::now().minus(CONNECTED_WITHIN_MINUTES.minutes()).timestamp();

    !token.is_expired() && token.last_used_at.is_some_and(|used| used >= since)
}

/// The client that last used a token, such as `claude-code 2.1.0`, as it introduced itself.
#[model(table = "mcp_token_clients")]
pub(crate) struct TokenClient {
    pub(crate) id: i64,
    pub(crate) token_id: i64,
    pub(crate) name: String,
    pub(crate) created_at: Timestamp,
    pub(crate) updated_at: Timestamp,
}

/// Who is using a token, as far as the request tells.
#[derive(Clone, Debug)]
pub(crate) enum Client<'a> {
    /// Its name and version, as it introduced itself to the protocol.
    Introduced(String),
    /// Its `User-Agent`, only a guess.
    Agent(&'a str),
    /// Nothing tells.
    Unknown,
}

/// Notes which client used `token`, as often as the API tokens note its use, at most once a minute, and right away
/// when the client introduces itself with `initialize`. A browser-like name is only a guess, so it never replaces one
/// the client gave itself.
pub(crate) async fn note_client(token: &ApiToken, client: Client<'_>, introducing: bool) -> laravel::Result<()> {
    let recently = laravel::now().minus(1.minutes()).timestamp();
    let due = introducing || token.last_used_at.is_none_or(|used| used < recently);
    if !due {
        return Ok(());
    }

    let (name, renames) = match client {
        Client::Introduced(name) => (shortened(&name), true),
        Client::Agent(agent) => (shortened(agent), false),
        Client::Unknown => return Ok(()),
    };
    if name.is_empty() {
        return Ok(());
    }
    let row = row!(TokenClient {
        token_id: token.id,
        name
    });
    if renames {
        TokenClient::upsert([row], [TokenClient::token_id], [TokenClient::name]).await?;
    } else {
        TokenClient::upsert([row], [TokenClient::token_id], [TokenClient::updated_at]).await?;
    }

    Ok(())
}

/// A client's name as kept: no control or format characters, at most [`LONGEST_CLIENT`] characters.
fn shortened(name: &str) -> String {
    name.chars()
        .filter(|&character| !character.is_control() && !is_format(character))
        .take(LONGEST_CLIENT)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Whether `character` is a format character (Unicode's general category `Cf`), such as a right-to-left override or a
/// zero width space: invisible, yet able to turn a name around or hide in it, so that a holder could pass their token's
/// client off as another on the administrator's page.
fn is_format(character: char) -> bool {
    get_general_category(character) == GeneralCategory::Format
}

/// The name of the client that last used each of `tokens`, by the token's id, read in one query. A token no client
/// has used yet has none.
///
/// # Errors
///
/// When the clients can't be read.
pub async fn last_clients_of(tokens: &[ApiToken]) -> laravel::Result<HashMap<i64, String>> {
    if tokens.is_empty() {
        return Ok(HashMap::new());
    }

    let clients = TokenClient::query()
        .filter(TokenClient::token_id.is_in(tokens.iter().map(|token| token.id).collect::<Vec<_>>()))
        .get()
        .await?;

    Ok(clients
        .into_iter()
        .map(|client| (client.token_id, client.name))
        .collect())
}

/// A token as a page lists it, with the URL that revokes it.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpToken"))]
pub struct ListedToken {
    id: i64,
    name: String,
    areas: Vec<ListedArea>,
    /// Given every ability, so every area its account may reach, also one added later.
    every_area: bool,
    access: Access,
    #[cfg_attr(feature = "typescript", ts(as = "String"))]
    created_at: Timestamp,
    #[cfg_attr(feature = "typescript", ts(as = "Option<String>"))]
    last_used_at: Option<Timestamp>,
    /// The client that used it last, as it introduced itself.
    last_client: Option<String>,
    /// Used within the last ten minutes.
    connected: bool,
    #[cfg_attr(feature = "typescript", ts(as = "String"))]
    expires_at: Timestamp,
    expired: bool,
    /// Where to revoke it; none for whoever may only look.
    revoke: Option<String>,
    /// Whose it is, among everyone's tokens, and where to see them.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    holder: Option<ListedHolder>,
}

/// An area a token reaches, as the application declares it.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpTokenArea"))]
struct ListedArea {
    name: &'static str,
    label: &'static str,
}

/// Whose a token is, among everyone's tokens.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpTokenHolder"))]
struct ListedHolder {
    name: String,
    /// Where to see them, if the person asking may.
    href: Option<String>,
    /// What the holder is, when it isn't a user, such as a service account.
    kind: Option<String>,
}

impl ListedToken {
    /// `token` of a holder whose areas are `A`, for a list; an area the application no longer declares is left out.
    /// For a list of several, [`ListedToken::all`] reads their clients at once.
    ///
    /// # Errors
    ///
    /// When the client that last used it can't be read.
    pub async fn new<A: McpArea>(token: ApiToken, revoke: String) -> laravel::Result<Self> {
        let mut clients = last_clients_of(std::slice::from_ref(&token)).await?;
        let client = clients.remove(&token.id);

        Ok(Self::listed(token, client, &Areas::of::<A>(), revoke))
    }

    /// `tokens` of a holder whose areas are `A`, in their order, each with the URL `revoke` gives for it, such as
    /// `|token| route!(destroy, token)`. The clients that last used them are read in one query, however many there
    /// are.
    ///
    /// # Errors
    ///
    /// When the clients can't be read, or whatever `revoke` fails with.
    pub async fn all<A: McpArea>(
        tokens: Vec<ApiToken>,
        mut revoke: impl FnMut(&ApiToken) -> laravel::Result<String>,
    ) -> laravel::Result<Vec<Self>> {
        let mut clients = last_clients_of(&tokens).await?;
        let areas = Areas::of::<A>();

        tokens
            .into_iter()
            .map(|token| {
                let revoke = revoke(&token)?;
                let client = clients.remove(&token.id);
                Ok(Self::listed(token, client, &areas, revoke))
            })
            .collect()
    }

    pub(crate) fn listed(token: ApiToken, last_client: Option<String>, areas: &Areas, revoke: String) -> Self {
        Self {
            id: token.id,
            expired: token.is_expired(),
            connected: is_connected(&token),
            access: access_of(&token),
            every_area: token.has_every_ability(),
            areas: areas
                .iter()
                .filter(|area| token.abilities.0.iter().any(|held| held == area.name))
                .map(|area| ListedArea {
                    name: area.name,
                    label: area.label,
                })
                .collect(),
            name: token.name,
            created_at: token.created_at,
            last_used_at: token.last_used_at,
            last_client,
            expires_at: token.expires_at,
            revoke: Some(revoke),
            holder: None,
        }
    }

    /// As listed among the tokens of everyone: with whose it is, under `name`, where to see them, if anywhere, and
    /// what they are, such as "Service account", when the application has more than one kind of holder.
    #[must_use]
    pub fn held_by(self, name: String, href: Option<String>, kind: Option<String>) -> Self {
        Self {
            holder: Some(ListedHolder { name, href, kind }),
            ..self
        }
    }

    /// Without the URL that revokes it, for whoever may only look.
    #[must_use]
    pub fn locked(self) -> Self {
        Self { revoke: None, ..self }
    }
}
