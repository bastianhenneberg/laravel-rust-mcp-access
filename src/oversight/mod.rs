//! Everyone's tokens and the log of what they did, for whoever looks after MCP: the routes behind
//! [`admin_routes`](crate::admin_routes), and what the application answers for them through [`McpAdministration`].
//!
//! [`tokens::list`] and [`actions::list`] give the same lists to the application's own code, such as an MCP tool.

pub mod actions;
mod listing;
pub mod tokens;

pub use listing::Direction;

use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;

use laravel::auth::Authenticatable;
use laravel::db::{self, Condition, col};
use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use serde::Serialize;

use laravel_rust_api_tokens::HasApiTokens;

use crate::McpHolder;

/// A holder of tokens as the lists and the URL name it, `<kind>:<id>` such as `user:5`: user 5 and service account
/// 5 are two holders.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(into = "String")]
pub struct Holder {
    /// The kind it is stored as, such as [`USER`](laravel_rust_api_tokens::USER).
    pub kind: String,
    /// Its key among holders of its kind.
    pub id: i64,
}

impl Holder {
    /// The holder of `kind` with `id`.
    #[must_use]
    pub fn new(kind: impl Into<String>, id: i64) -> Self {
        Self { kind: kind.into(), id }
    }

    /// The holder of `kind` with `id`, as a URL names it; none when `kind` is empty or holds a control character,
    /// which no kind does and the database would refuse.
    pub(crate) fn named(kind: &str, id: i64) -> Option<Self> {
        (!kind.is_empty() && !kind.chars().any(char::is_control)).then(|| Self::new(kind, id))
    }

    /// The holder `holder` is, with its key as tokens store it.
    ///
    /// # Errors
    ///
    /// When its key doesn't fit a signed 64-bit integer, as no token can be stored for it.
    pub fn of<H: HasApiTokens>(holder: &H) -> laravel::Result<Self> {
        let id = holder
            .token_holder_id()
            .try_into()
            .map_err(|_too_large| laravel::Error::msg("A token holder's key must fit a signed 64-bit integer."))?;

        Ok(Self::new(holder.holder_kind(), id))
    }
}

impl fmt::Display for Holder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind, self.id)
    }
}

impl From<Holder> for String {
    fn from(holder: Holder) -> Self {
        holder.to_string()
    }
}

impl FromStr for Holder {
    type Err = InvalidHolder;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (kind, id) = text.split_once(':').ok_or(InvalidHolder)?;
        let id = id.parse().map_err(|_not_a_key| InvalidHolder)?;

        Self::named(kind, id).ok_or(InvalidHolder)
    }
}

/// Text that names no holder: it isn't `<kind>:<id>` with a kind and a whole number as the id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidHolder;

impl fmt::Display for InvalidHolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("A holder is written as <kind>:<id>, such as user:5.")
    }
}

impl std::error::Error for InvalidHolder {}

/// Whose tokens and log entries someone may learn of. Everyone else is left out of every list, count and filter, and
/// asking for them by id answers as if they didn't exist.
#[derive(Debug)]
pub enum Visible {
    /// Everyone's.
    Everyone,
    /// Everyone's but those of these holders, each set a query for the ids of one kind, such as the super admins.
    Except(Vec<HolderIds>),
    /// Only those of these holders, such as one's own.
    Only(Vec<Holder>),
}

/// Holders of one kind, as a query that selects their ids, so a list leaves them out within its own query.
#[derive(Debug)]
pub struct HolderIds {
    kind: &'static str,
    ids: db::Builder,
}

impl HolderIds {
    /// The holders of `kind` whose ids `ids` selects, such as
    /// `User::query().filter(User::is_super_admin.eq(true)).select_column(User::id)`.
    #[must_use]
    pub fn new(kind: &'static str, ids: db::Builder) -> Self {
        Self { kind, ids }
    }
}

impl Visible {
    /// The condition on a table with `holder_type` and `holder_id` that keeps only what may be seen.
    pub(crate) fn condition(self) -> Condition {
        match self {
            Visible::Everyone => db::all(Vec::<Condition>::new()),
            Visible::Except(sets) => db::all(
                sets.into_iter()
                    .map(|set| col("holder_type").ne(set.kind) | col("holder_id").is_not_in(set.ids)),
            ),
            Visible::Only(holders) => db::any(
                holders
                    .into_iter()
                    .map(|holder| col("holder_type").eq(holder.kind) & col("holder_id").eq(holder.id)),
            ),
        }
    }
}

/// A holder as someone looking after MCP sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    /// Its name.
    pub name: String,
    /// Where they see the account, if they may.
    pub href: Option<String>,
    /// Whether they may revoke its tokens; only asked [`Asking::Revoking`], otherwise `false`.
    pub may_revoke: bool,
}

/// What a page needs to know of the holders it asks [`McpAdministration::describe`] about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asking {
    /// How they show: the log, which revokes nothing.
    Names,
    /// How they show, and whether their tokens may be revoked: the list of tokens, and revoking.
    Revoking,
}

/// What was revoked, as [`McpAdministration::revoked`] hears of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Revoked {
    /// One token, by its name.
    Token(String),
    /// Every token of the holder, by how many there were.
    All(u64),
}

/// What only the application knows about the people who look after MCP: who may open the pages, whose tokens they
/// may see, how a holder shows for them, and whether they may revoke its tokens.
///
/// The package asks before it reads any input, and leaves out whatever [`visible`](Self::visible) and
/// [`describe`](Self::describe) leave out. Hand it to the provider with
/// [`administered_by`](crate::McpAccessServiceProvider::administered_by); an application whose only holders are its users
/// may hand in [`OwnTokens`]. Without either, the pages answer `404` to everyone.
///
/// Who may open the pages has no default: an administration without [`may_oversee`](Self::may_oversee) and
/// [`may_switch`](Self::may_switch) doesn't compile.
///
/// ```compile_fail,E0046
/// use std::collections::HashMap;
///
/// # use laravel::auth::Authenticatable;
/// use laravel_rust_mcp_access::{Asking, Described, Holder, McpAdministration, Visible};
///
/// # #[derive(Clone)]
/// struct User;
/// # impl Authenticatable for User {
/// #     type Id = i64;
/// #     fn auth_id(&self) -> i64 { 1 }
/// #     fn auth_password(&self) -> Option<&laravel::hash::PasswordHash> { None }
/// #     fn remember_token(&self) -> Option<&str> { None }
/// # }
/// struct Administration;
///
/// impl McpAdministration for Administration {
///     type Admin = User;
///
///     async fn visible(&self, _admin: &User) -> laravel::Result<Visible> {
///         Ok(Visible::Only(Vec::new()))
///     }
///
///     async fn describe(
///         &self,
///         _admin: &User,
///         _holders: Vec<Holder>,
///         _asking: Asking,
///     ) -> laravel::Result<HashMap<Holder, Described>> {
///         Ok(HashMap::new())
///     }
/// }
/// ```
pub trait McpAdministration: Send + Sync + 'static {
    /// The person signed in on the pages.
    type Admin: Authenticatable + Send + Sync + 'static;

    /// Whether `admin` may open the pages of [`admin_routes`](crate::admin_routes), to see what
    /// [`visible`](Self::visible) shows them. Asked before every one of those routes reads its input; to someone who
    /// may not, they answer `404`. The application always answers it: there is no default.
    fn may_oversee(&self, admin: &Self::Admin) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Whether `admin` may switch MCP and its areas for the whole installation, on the page of
    /// [`settings_routes`](crate::settings_routes). Asked before those routes read their input; to someone who may
    /// not, they answer `404`. Usually stricter than [`may_oversee`](Self::may_oversee), such as super admins only.
    /// The application always answers it: there is no default.
    fn may_switch(&self, admin: &Self::Admin) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Whose tokens and log entries `admin` may learn of.
    fn visible(&self, admin: &Self::Admin) -> impl Future<Output = laravel::Result<Visible>> + Send;

    /// The holders among `holders` that are still there and that `admin` may learn of, as they show for them. A
    /// holder missing from the answer is left out, and asking for it answers `404`. Whether `admin` may revoke their
    /// tokens is only asked when `asking` is [`Asking::Revoking`], so the log needn't pay for it.
    fn describe(
        &self,
        admin: &Self::Admin,
        holders: Vec<Holder>,
        asking: Asking,
    ) -> impl Future<Output = laravel::Result<HashMap<Holder, Described>>> + Send;

    /// Whether `admin` may learn of `holder` while it holds no token, so a filter on it keeps its name after its last
    /// token is gone. By default not.
    fn may_name_without_tokens(
        &self,
        admin: &Self::Admin,
        holder: &Holder,
    ) -> impl Future<Output = laravel::Result<bool>> + Send {
        let _ = (admin, holder);
        std::future::ready(Ok(false))
    }

    /// What a holder of `kind` is called next to its name, such as "service account"; nothing for the application's
    /// users.
    fn kind_label(&self, kind: &str) -> Option<String> {
        let _ = kind;
        None
    }

    /// The names under which `admin` may read who made the changes in the browser on one page of the log, asked once
    /// for all of `holders`, such as to hide someone `admin` may not learn of. A holder left out of the answer shows by
    /// the name the entry keeps, as by default every one does.
    fn made_by(
        &self,
        admin: &Self::Admin,
        holders: Vec<Holder>,
    ) -> impl Future<Output = laravel::Result<HashMap<Holder, String>>> + Send {
        let _ = (admin, holders);
        std::future::ready(Ok(HashMap::new()))
    }

    /// After `admin` revoked tokens of `holder`, such as to note it in the log of a holder that works only through
    /// tokens. By default nothing.
    fn revoked(
        &self,
        admin: &Self::Admin,
        holder: &Holder,
        revoked: Revoked,
    ) -> impl Future<Output = laravel::Result<()>> + Send {
        let _ = (admin, holder, revoked);
        std::future::ready(Ok(()))
    }
}

/// The answers of an application whose only holders are its users, of type `U`: everyone sees and revokes only
/// their own tokens.
///
/// Nobody switches MCP for the installation through them; an application that offers the page of
/// [`settings_routes`](crate::settings_routes) answers with its own [`McpAdministration`].
pub struct OwnTokens<U>(PhantomData<fn() -> U>);

impl<U> OwnTokens<U> {
    /// The answers for users of type `U`.
    #[must_use]
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

impl<U> Default for OwnTokens<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> fmt::Debug for OwnTokens<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnTokens")
    }
}

impl<U: McpHolder + Authenticatable> McpAdministration for OwnTokens<U> {
    type Admin = U;

    fn may_oversee(&self, _: &U) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(true))
    }

    fn may_switch(&self, _: &U) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(false))
    }

    fn visible(&self, admin: &U) -> impl Future<Output = laravel::Result<Visible>> + Send {
        std::future::ready(Holder::of(admin).map(|me| Visible::Only(vec![me])))
    }

    fn describe(
        &self,
        admin: &U,
        holders: Vec<Holder>,
        _: Asking,
    ) -> impl Future<Output = laravel::Result<HashMap<Holder, Described>>> + Send {
        std::future::ready(Holder::of(admin).map(|me| {
            holders
                .into_iter()
                .filter(|holder| *holder == me)
                .map(|holder| {
                    let described = Described {
                        name: admin.holder_name(),
                        href: None,
                        may_revoke: true,
                    };
                    (holder, described)
                })
                .collect()
        }))
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

/// [`McpAdministration`] without its admin type, so the routes need none: each call finds the person behind the
/// request itself.
pub(crate) trait Administer: Send + Sync {
    fn may_oversee<'a>(&'a self, request: &'a Request) -> Boxed<'a, bool>;
    fn may_switch<'a>(&'a self, request: &'a Request) -> Boxed<'a, bool>;
    fn visible<'a>(&'a self, request: &'a Request) -> Boxed<'a, Visible>;
    fn describe<'a>(
        &'a self,
        request: &'a Request,
        holders: Vec<Holder>,
        asking: Asking,
    ) -> Boxed<'a, HashMap<Holder, Described>>;
    fn may_name_without_tokens<'a>(&'a self, request: &'a Request, holder: &'a Holder) -> Boxed<'a, bool>;
    fn kind_label(&self, kind: &str) -> Option<String>;
    fn made_by<'a>(&'a self, request: &'a Request, holders: Vec<Holder>) -> Boxed<'a, HashMap<Holder, String>>;
    fn revoked<'a>(&'a self, request: &'a Request, holder: &'a Holder, revoked: Revoked) -> Boxed<'a, ()>;
}

async fn admin<A: McpAdministration>(request: &Request) -> laravel::Result<A::Admin> {
    let admin: Option<A::Admin> = request.user().await?;

    admin.ok_or_else(|| laravel::abort(401))
}

struct Erased<A>(A);

impl<A: McpAdministration> Administer for Erased<A> {
    fn may_oversee<'a>(&'a self, request: &'a Request) -> Boxed<'a, bool> {
        Box::pin(async move {
            match request.user::<A::Admin>().await? {
                Some(admin) => self.0.may_oversee(&admin).await,
                None => Ok(false),
            }
        })
    }

    fn may_switch<'a>(&'a self, request: &'a Request) -> Boxed<'a, bool> {
        Box::pin(async move {
            match request.user::<A::Admin>().await? {
                Some(admin) => self.0.may_switch(&admin).await,
                None => Ok(false),
            }
        })
    }

    fn visible<'a>(&'a self, request: &'a Request) -> Boxed<'a, Visible> {
        Box::pin(async move { self.0.visible(&admin::<A>(request).await?).await })
    }

    fn describe<'a>(
        &'a self,
        request: &'a Request,
        holders: Vec<Holder>,
        asking: Asking,
    ) -> Boxed<'a, HashMap<Holder, Described>> {
        Box::pin(async move { self.0.describe(&admin::<A>(request).await?, holders, asking).await })
    }

    fn may_name_without_tokens<'a>(&'a self, request: &'a Request, holder: &'a Holder) -> Boxed<'a, bool> {
        Box::pin(async move {
            self.0
                .may_name_without_tokens(&admin::<A>(request).await?, holder)
                .await
        })
    }

    fn kind_label(&self, kind: &str) -> Option<String> {
        self.0.kind_label(kind)
    }

    fn made_by<'a>(&'a self, request: &'a Request, holders: Vec<Holder>) -> Boxed<'a, HashMap<Holder, String>> {
        Box::pin(async move { self.0.made_by(&admin::<A>(request).await?, holders).await })
    }

    fn revoked<'a>(&'a self, request: &'a Request, holder: &'a Holder, revoked: Revoked) -> Boxed<'a, ()> {
        Box::pin(async move { self.0.revoked(&admin::<A>(request).await?, holder, revoked).await })
    }
}

/// The answers when the application gave none: nobody's tokens are seen.
struct Nobody;

impl Administer for Nobody {
    fn may_oversee<'a>(&'a self, _: &'a Request) -> Boxed<'a, bool> {
        Box::pin(std::future::ready(Ok(false)))
    }

    fn may_switch<'a>(&'a self, _: &'a Request) -> Boxed<'a, bool> {
        Box::pin(std::future::ready(Ok(false)))
    }

    fn visible<'a>(&'a self, _: &'a Request) -> Boxed<'a, Visible> {
        Box::pin(std::future::ready(Ok(Visible::Only(Vec::new()))))
    }

    fn describe<'a>(&'a self, _: &'a Request, _: Vec<Holder>, _: Asking) -> Boxed<'a, HashMap<Holder, Described>> {
        Box::pin(std::future::ready(Ok(HashMap::new())))
    }

    fn may_name_without_tokens<'a>(&'a self, _: &'a Request, _: &'a Holder) -> Boxed<'a, bool> {
        Box::pin(std::future::ready(Ok(false)))
    }

    fn kind_label(&self, _: &str) -> Option<String> {
        None
    }

    fn made_by<'a>(&'a self, _: &'a Request, _: Vec<Holder>) -> Boxed<'a, HashMap<Holder, String>> {
        Box::pin(std::future::ready(Ok(HashMap::new())))
    }

    fn revoked<'a>(&'a self, _: &'a Request, _: &'a Holder, _: Revoked) -> Boxed<'a, ()> {
        Box::pin(std::future::ready(Ok(())))
    }
}

/// The application's answers, as the provider keeps them.
#[derive(Clone)]
pub(crate) struct Administration(pub(crate) Arc<dyn Administer>);

impl Administration {
    pub(crate) fn of(administration: impl McpAdministration) -> Self {
        Self(Arc::new(Erased(administration)))
    }

    pub(crate) fn nobody() -> Self {
        Self(Arc::new(Nobody))
    }
}

impl fmt::Debug for Administration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Administration")
    }
}

/// Lets only someone [`McpAdministration::may_oversee`] admits through, before a route of
/// [`admin_routes`](crate::admin_routes) reads its input: `404` for everyone else. Behind the framework's
/// `Authenticate`, which sends a guest to the login.
pub(crate) struct MayOversee;

impl Middleware for MayOversee {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let administration = laravel::resolve::<Administration>().await?;
        laravel::abort_unless(administration.0.may_oversee(&request).await?, 404)?;

        Ok(next.run(request).await)
    }
}

/// Lets only someone [`McpAdministration::may_switch`] admits through, before a route of
/// [`settings_routes`](crate::settings_routes) reads its input: `404` for everyone else. Behind the framework's
/// `Authenticate`, which sends a guest to the login.
pub(crate) struct MaySwitch;

impl Middleware for MaySwitch {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let administration = laravel::resolve::<Administration>().await?;
        laravel::abort_unless(administration.0.may_switch(&request).await?, 404)?;

        Ok(next.run(request).await)
    }
}

/// The names of the application's tools that write, as the log's filter offers them.
#[derive(Clone, Debug)]
pub(crate) struct WritingTools(pub(crate) Vec<&'static str>);
