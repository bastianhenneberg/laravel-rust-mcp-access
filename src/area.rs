use std::fmt;

use laravel::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_api_tokens::{Ability, ApiToken, HasApiTokens, Text, text};
use serde::{Deserialize, Serialize};

use crate::entrance::Agent;
use crate::notice::Notice;
use crate::settings::McpSettings;

/// The ability that lets a token change things: without it, a token sees only the tools that read.
///
/// Give it to the application's tokens through [`Access::ReadWrite`]; a holder whose
/// [`may_grant`](HasApiTokens::may_grant) refuses it can only issue tokens that read, and their tokens stop writing.
pub const WRITE: Ability = Ability::new("mcp:write", text!("Change things through MCP"));

/// How far a token may act within its areas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpTokenAccess"))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Access {
    /// Only the tools that read.
    Read,
    /// Every tool of its areas, as far as its holder may.
    ReadWrite,
}

/// The parts of the application a token may be limited to, usually an enum, so that code deciding who reaches which
/// part matches every one of them:
///
/// ```
/// use laravel_rust_api_tokens::{Ability, text};
/// use laravel_rust_mcp_access::McpArea;
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
/// #[serde(rename_all = "snake_case")]
/// pub enum Area {
///     Notes,
///     Admin,
/// }
///
/// impl McpArea for Area {
///     const ALL: &'static [Self] = &[Area::Notes, Area::Admin];
///
///     fn ability(self) -> Ability {
///         const NOTES: Ability = Ability::new("notes", text!("Notes")).preselected();
///         const ADMIN: Ability = Ability::new("admin", text!("Administration"));
///
///         match self {
///             Area::Notes => NOTES,
///             Area::Admin => ADMIN,
///         }
///     }
/// }
/// ```
///
/// Each area is an API token [`Ability`]: a token reaches an area while it has the area's ability, and its holder may
/// still [reach](McpHolder::may_reach) the area and [grant](HasApiTokens::may_grant) the ability. Declare the abilities
/// as `const`s, so a misspelled name stops the build, and hand them to the API tokens' provider with
/// [`abilities`](crate::abilities). The ability's name is stored with each token and its label shown on the pages; one
/// that is [preselected](Ability::preselected) is ticked for a new token.
pub trait McpArea: Copy + Eq + fmt::Debug + Send + Sync + 'static {
    /// Every area, in the order the pages show them.
    const ALL: &'static [Self];

    /// The ability a token needs to reach the area.
    fn ability(self) -> Ability;

    /// The stable name stored with each token, the name of its [`ability`](Self::ability).
    fn name(self) -> &'static str {
        self.ability().name()
    }

    /// The area whose ability is `ability`, if any, such as to answer [`HasApiTokens::may_grant`] with a `match`.
    #[must_use]
    fn of(ability: &Ability) -> Option<Self> {
        Self::named(ability.name())
    }

    /// The area stored as `name`, if the application still declares it.
    #[must_use]
    fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|area| area.name() == name)
    }
}

/// The abilities of `A`'s areas and [`WRITE`], for the API tokens' provider next to the application's own:
///
/// ```no_run
/// # use laravel_rust_api_tokens::{Abilities, ApiTokensServiceProvider};
/// # fn example() { let _ =
/// ApiTokensServiceProvider::new::<User>()
///     .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Area>()))
/// # ; }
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
pub fn abilities<A: McpArea>() -> impl Iterator<Item = Ability> {
    A::ALL.iter().map(|area| area.ability()).chain([WRITE])
}

/// An area as the pages and the switches know it, without the application's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct DeclaredArea {
    pub(crate) name: &'static str,
    pub(crate) label: Text,
    pub(crate) preselected: bool,
}

/// Every area the application declares, in the order its pages show them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Areas(Vec<DeclaredArea>);

impl Areas {
    pub(crate) fn of<A: McpArea>() -> Self {
        Self(
            A::ALL
                .iter()
                .map(|area| {
                    let ability = area.ability();
                    DeclaredArea {
                        name: ability.name(),
                        label: ability.label(),
                        preselected: ability.is_preselected(),
                    }
                })
                .collect(),
        )
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &DeclaredArea> {
        self.0.iter()
    }

    /// The area stored under `name`, if the application still declares it.
    pub(crate) fn find(&self, name: &str) -> Option<DeclaredArea> {
        self.0.iter().find(|area| area.name == name).copied()
    }

    /// The first name declared twice, if any.
    pub(crate) fn duplicate(&self) -> Option<&'static str> {
        self.0
            .iter()
            .enumerate()
            .find(|(index, area)| self.0[..*index].iter().any(|earlier| earlier.name == area.name))
            .map(|(_, area)| area.name)
    }
}

/// An area offered for a new token: one switched off, or all while MCP is, is shown but can't be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpArea"))]
pub struct OfferedArea {
    /// The stable name stored with each token.
    pub name: &'static str,
    /// What people read on the page, in English: the page translates it.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub label: Text,
    /// Whether a new token reaches it unless its owner unticks it.
    pub preselected: bool,
    /// Whether it is switched off for now.
    pub closed: bool,
}

/// The areas `holder` may give a token, each marked when it is switched off for now.
///
/// # Errors
///
/// When [`HasApiTokens::grantable`] fails, such as when the holder's permissions can't be read, or when the
/// [switches](McpSettings) can't be read.
pub async fn offered_to<H: McpHolder>(holder: &H) -> laravel::Result<Vec<OfferedArea>> {
    let settings = McpSettings::current().await?;
    let asked: Vec<Ability> = H::Area::ALL.iter().map(|area| area.ability()).collect();
    let granted = holder.grantable(asked).await?;
    let reachable = reachable(holder).await?;

    Ok(reachable
        .into_iter()
        .map(McpArea::ability)
        .filter(|ability| granted.iter().any(|granted| granted.name() == ability.name()))
        .map(|ability| OfferedArea {
            name: ability.name(),
            label: ability.label(),
            preselected: ability.is_preselected(),
            closed: settings.closes(ability.name()),
        })
        .collect())
}

/// How a holder is asked whether they [reach](McpHolder::may_reach) an area.
#[derive(Debug, Clone, Copy)]
pub enum Reach<'a> {
    /// To give the area: on the token form, an authorization server's consent page and the pages that list the areas
    /// a holder may tick.
    Granting,
    /// Through this token, which a request came with.
    Through(&'a ApiToken),
    /// Through this agent, which called through one of the application's [entrances](crate::McpEntrance) as the
    /// holder, such as while the holder lets agents into the area.
    Agent(&'a Agent),
}

/// Whoever holds tokens, as far as MCP needs to know them beyond [`HasApiTokens`]: the application's users, and perhaps
/// service accounts.
///
/// A token reaches an area while its holder may [reach](Self::may_reach) it and [grant](HasApiTokens::may_grant) its
/// ability, both asked on every request, so a token never does more than its holder may now.
pub trait McpHolder: HasApiTokens {
    /// The application's areas.
    type Area: McpArea;

    /// What the log calls it, kept with each entry so the entry still says who it was once the holder is gone.
    fn holder_name(&self) -> String;

    /// Whether the holder may use MCP at all right now, such as while they hold the application's permission for it.
    /// Checked on every request after the token, so a token stops working for MCP the moment this no longer holds.
    fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Whether the holder may reach `area`, such as an administrator the administration, when [`Reach`] says how: to
    /// give it to a token, or through the token a request came with, which the application may hold to less than the
    /// holder, such as an everyday token of an administrator that leaves out what only a token ticked for it reaches.
    /// Answer with a `match` over every area, so that an area added later stays closed until the application decides
    /// who reaches it: unlike [`may_grant`](HasApiTokens::may_grant), which grants everything unless the application
    /// says otherwise, this has no default.
    fn may_reach(&self, area: Self::Area, reach: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Runs `work`, everything a request does after it signed in, in the holder's language. Without translations, as
    /// it is.
    fn speaking<T>(&self, work: impl Future<Output = T> + Send) -> impl Future<Output = T> + Send {
        work
    }

    /// What the package tells a client, in the holder's language, a plural message by its
    /// [`count`](Notice::count). Without translations, the English.
    fn translate(&self, notice: Notice) -> String {
        notice.english()
    }

    /// Validation messages in the holder's language. Without translations, as they are.
    fn translate_errors(&self, errors: InvalidInput) -> InvalidInput {
        errors
    }
}

/// Answers [`HasApiTokens::may_grant`] for the areas: an area's ability goes only to who may reach it.
///
/// So whatever offers abilities, the token form or an authorization server's consent page, offers only the areas the
/// holder [reaches](McpHolder::may_reach). Every other ability, [`WRITE`] and the application's own, is given: answer
/// those before asking this, when the application limits them.
///
/// ```no_run
/// # use laravel_rust_api_tokens::{Ability, HasApiTokens};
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
/// impl HasApiTokens for User {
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
///     async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
///         laravel_rust_mcp_access::may_grant(self, ability).await
///     }
/// }
/// # fn main() {}
/// ```
///
/// # Errors
///
/// When [`McpHolder::may_reach`] fails.
pub async fn may_grant<H: McpHolder>(holder: &H, ability: &Ability) -> laravel::Result<bool> {
    match H::Area::of(ability) {
        Some(area) => holder.may_reach(area, Reach::Granting).await,
        None => Ok(true),
    }
}

/// The areas `holder` may reach, in the order the pages show them.
pub(crate) async fn reachable<H: McpHolder>(holder: &H) -> laravel::Result<Vec<H::Area>> {
    let mut reachable = Vec::new();
    for &area in H::Area::ALL {
        if holder.may_reach(area, Reach::Granting).await? {
            reachable.push(area);
        }
    }

    Ok(reachable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Twice {
        Notes,
        Contacts,
        MoreNotes,
    }

    impl McpArea for Twice {
        const ALL: &'static [Self] = &[Twice::Notes, Twice::Contacts, Twice::MoreNotes];

        fn ability(self) -> Ability {
            match self {
                Twice::Notes | Twice::MoreNotes => Ability::new("notes", text!("Notes")),
                Twice::Contacts => Ability::new("contacts", text!("Contacts")),
            }
        }
    }

    #[test]
    fn an_area_declared_twice_is_named() {
        assert_eq!(Areas::of::<Twice>().duplicate(), Some("notes"));
        assert_eq!(Areas::of::<Twice>().iter().count(), 3);
    }
}
