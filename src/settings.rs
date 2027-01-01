use std::collections::BTreeMap;
use std::sync::OnceLock;

use laravel::config::features::Store;
use laravel::db::{self, col};
use laravel::feature::{self, Feature, flag};
use laravel::prelude::{Enum, Request, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::area::{Areas, McpArea};
use crate::events::McpSettingsChanged;
use crate::oversight::Administration;
use crate::switch::endpoint;

/// How often a change of the switches is tried when the database ends it for a conflict with another.
const CONFLICT_ATTEMPTS: u32 = 3;

/// How far tokens reach into an [area](McpArea), as the installation's administrator switched it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpAreaState"))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum AreaState {
    /// As far as each token and its holder may.
    #[default]
    On,
    /// Only its tools that read.
    ReadOnly,
    /// Not at all: its tools are hidden, and no new token may reach it.
    Off,
}

impl AreaState {
    /// Every state, from the most open.
    pub const ALL: &'static [AreaState] = &[AreaState::On, AreaState::ReadOnly, AreaState::Off];

    /// Whether tokens may do more in this state than in `other`.
    const fn is_more_open_than(self, other: Self) -> bool {
        match self {
            AreaState::On => !matches!(other, AreaState::On),
            AreaState::ReadOnly => matches!(other, AreaState::Off),
            AreaState::Off => false,
        }
    }
}

/// What is switched for MCP in the whole installation: the [switch](crate::endpoint) and, kept apart from it under
/// `mcp-access_areas` in the application's feature store, the state of each area.
///
/// Tokens stay whatever is switched: they only rest while MCP or their areas are off, and work again once switched back
/// on. Switching MCP off and on again leaves the areas as they were.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct McpSettings {
    enabled: bool,
    areas: BTreeMap<String, AreaState>,
}

impl McpSettings {
    /// The switches as stored; read from the store once per request however often asked.
    ///
    /// A state this version doesn't know, such as one a newer version or a hand wrote, switches its area off. States
    /// stored as anything but a map or switched off as a flag (`false`) switch every area off, and stay stored as they
    /// are until the settings are saved. States not stored as JSON at all, or gone, are replaced by a value that
    /// switches every area off, too. Each comes with a warning in the log: a switch nobody can read is no reason to
    /// open an area. Only where no states were ever stored, every area is on.
    ///
    /// # Errors
    ///
    /// When the feature store can't be read.
    pub async fn current() -> laravel::Result<Self> {
        let declared = laravel::resolve::<Areas>().await?;
        let stored = feature::value(area_states).await?;
        if !feature::active(areas_stored).await? {
            // Noted only once the states are stored, by this or an earlier version: a request reading them for the
            // first time at the same moment would otherwise take the note for states that are gone.
            feature::activate(areas_stored).await?;
        }
        let areas = if let Some(stored) = stored {
            readable(stored, &declared)
        } else {
            tracing::warn!(
                "The MCP areas' switches are switched off as a flag, so every area is off until they are saved."
            );
            all_off(&declared)
        };

        Ok(Self {
            enabled: feature::active(endpoint).await?,
            areas,
        })
    }

    /// Whether the endpoint answers at all: the [switch](crate::endpoint).
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The state of `area`; [on](AreaState::On) unless switched.
    #[must_use]
    pub fn state(&self, area: impl McpArea) -> AreaState {
        self.state_of(area.name())
    }

    /// Whether no token reaches `area` for now, because it or MCP as a whole is off.
    #[must_use]
    pub fn closes_area(&self, area: impl McpArea) -> bool {
        self.closes(area.name())
    }

    /// With MCP as a whole switched on or off; [`save`](Self::save) stores it.
    #[must_use]
    pub fn with_enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    /// With `area` switched to `state`; [`save`](Self::save) stores it.
    #[must_use]
    pub fn with_state(mut self, area: impl McpArea, state: AreaState) -> Self {
        if state == AreaState::On {
            self.areas.remove(area.name());
        } else {
            self.areas.insert(area.name().to_owned(), state);
        }
        self
    }

    /// Switches as the settings page saves them: `enabled`, and each area away from on, by name.
    pub(crate) fn switched(enabled: bool, areas: BTreeMap<String, AreaState>) -> Self {
        Self { enabled, areas }
    }

    /// Stores the switches for every later request, all or none, and dispatches
    /// [`McpSettingsChanged`](crate::events::McpSettingsChanged) when they differ from what was stored.
    ///
    /// Two changes at the same moment run one after the other where the feature store is the application's database,
    /// and the second is compared with what the first stored. With another feature store, a request or command that
    /// read the switches before it saves them, as with [`current`](Self::current), compares with what it read: the
    /// feature store reads a flag once per request.
    ///
    /// # Errors
    ///
    /// When the feature store can't be read or written, or a listener of the event fails.
    pub async fn save(self) -> laravel::Result<()> {
        self.store(None, None).await?;

        Ok(())
    }

    /// Stores the switches as [`save`](Self::save) does, for the areas `declared` names: any other area is another
    /// build's, and keeps the state stored for it. Read as on if it were dropped, it would open what was closed once a
    /// build with it runs again. Where that opens anything, `opener` has to confirm it.
    pub(crate) async fn save_declared(self, declared: &Areas, opener: &Opener<'_>) -> laravel::Result<Outcome> {
        self.store(Some(declared), Some(opener)).await
    }

    async fn store(self, declared: Option<&Areas>, opener: Option<&Opener<'_>>) -> laravel::Result<Outcome> {
        let first_read = OnceLock::new();
        Box::pin(db::transaction_with_attempts(CONFLICT_ATTEMPTS, async |_| {
            let before = Self::held(&first_read).await?;
            let mut after = self.clone();
            if let Some(declared) = declared {
                after.areas.retain(|name, _| declared.find(name).is_some());
                let elsewhere = before.areas.iter().filter(|(name, _)| declared.find(name).is_none());
                after
                    .areas
                    .extend(elsewhere.map(|(name, state)| (name.clone(), *state)));
            }
            if let Some(refusal) = refusal_to_open(opener, &before, &after).await? {
                return Ok(Outcome::Unconfirmed(refusal));
            }
            after.switch_endpoint().await?;
            after.switch_areas().await?;
            McpSettingsChanged::dispatch_if_changed(before, after).await?;

            Ok(Outcome::Stored)
        }))
        .await
    }

    /// Switches MCP as a whole on or off for every later request, as the console does, and leaves the areas' states as
    /// they are stored. Dispatches [`McpSettingsChanged`](crate::events::McpSettingsChanged) when that changes it.
    pub(crate) async fn switch(enabled: bool) -> laravel::Result<()> {
        let enabled = Some(Switched {
            to: enabled,
            seen: None,
        });
        Changes {
            enabled,
            areas: BTreeMap::new(),
        }
        .store(None)
        .await?;

        Ok(())
    }

    /// The switches as the last change left them, once no other change is under way: the next one waits until this
    /// transaction ends. Read before that, `before` in the event could be what another change had already replaced.
    ///
    /// An attempt the database ended leaves its own writes behind where no rollback reaches: in what the framework
    /// remembers of each flag for the request, and in a store outside the database. Taken for the switches of before,
    /// they would hide the change from its event. So the next attempt reads the rows themselves or, outside the
    /// database, keeps to the `first_read`.
    async fn held(first_read: &OnceLock<Self>) -> laravel::Result<Self> {
        feature::activate(changing).await?;
        let read = Self::current().await?;

        if are_stored_in_this_transaction()? {
            Self::locked().await
        } else {
            Ok(first_read.get_or_init(|| read).clone())
        }
    }

    /// The switches in the feature store's table, their rows locked until the transaction ends. Read as
    /// [`current`](Self::current) reads them, which has stored each that was missing.
    async fn locked() -> laravel::Result<Self> {
        let rows: BTreeMap<String, String> = db::table(laravel::config().features.table.as_str())
            .filter(col("name").is_in([name_of(endpoint), name_of(area_states), name_of(areas_stored)]))
            .order_by(col("name").asc())
            .select(["name", "value"])
            .lock_for_update()
            .get::<(String, String)>()
            .await?
            .into_iter()
            .collect();
        let declared = laravel::resolve::<Areas>().await?;
        let states = rows
            .get(name_of(area_states))
            .and_then(|states| serde_json::from_str(states).ok());
        let were_stored = rows.get(name_of(areas_stored)).is_some_and(|stored| stored == "true");

        Ok(Self {
            enabled: rows.get(name_of(endpoint)).is_none_or(|enabled| enabled != "false"),
            areas: match states {
                Some(states) => readable(states, &declared),
                None if were_stored => all_off(&declared),
                None => BTreeMap::new(),
            },
        })
    }

    async fn switch_endpoint(&self) -> laravel::Result<()> {
        if self.enabled {
            feature::activate(endpoint).await
        } else {
            feature::deactivate(endpoint).await
        }
    }

    async fn switch_areas(&self) -> laravel::Result<()> {
        feature::activate_with(area_states, serde_json::to_value(&self.areas)?).await
    }

    /// Whether `other` switches MCP and every area as these do, whether an area that is on is stored as on or not at
    /// all.
    pub(crate) fn switches_like(&self, other: &Self) -> bool {
        self.enabled == other.enabled
            && self
                .areas
                .keys()
                .chain(other.areas.keys())
                .all(|name| self.state_of(name) == other.state_of(name))
    }

    /// Whether tokens may do more anywhere than with `before`: MCP is switched on, or an area is more open. An area
    /// counts while MCP is off, too: it would be open once MCP is back on.
    fn open_more_than(&self, before: &Self) -> bool {
        let opens_an_area = self
            .areas
            .keys()
            .chain(before.areas.keys())
            .any(|name| self.state_of(name).is_more_open_than(before.state_of(name)));

        opens_an_area || (self.enabled && !before.enabled)
    }

    /// The state of the area stored as `name`.
    pub(crate) fn state_of(&self, name: &str) -> AreaState {
        self.areas.get(name).copied().unwrap_or_default()
    }

    /// Whether no token reaches the area stored as `name` for now.
    pub(crate) fn closes(&self, name: &str) -> bool {
        !self.enabled || self.state_of(name) == AreaState::Off
    }
}

/// A switch moved to a new state.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Switched<T> {
    pub(crate) to: T,
    /// The state whoever moved it saw before, if they said so.
    pub(crate) seen: Option<T>,
}

impl<T: Copy + PartialEq> Switched<T> {
    /// The state to store over `held`: a switch left as it was seen stays as it is held now. None when someone else
    /// moved it to a third state meanwhile, which whoever moved it now hasn't seen.
    fn over(self, held: T) -> Option<T> {
        match self.seen {
            Some(seen) if seen == self.to => Some(held),
            Some(seen) if held != seen && held != self.to => None,
            _ => Some(self.to),
        }
    }
}

/// The switches someone moved; every other stays as it is stored.
#[derive(Debug, Default)]
pub(crate) struct Changes {
    pub(crate) enabled: Option<Switched<bool>>,
    /// Each moved area by its name.
    pub(crate) areas: BTreeMap<String, Switched<AreaState>>,
}

/// What became of a change of the switches.
#[derive(Debug)]
pub(crate) enum Outcome {
    Stored,
    /// Nothing was stored: someone else had moved one of the switches since it was seen.
    MovedMeanwhile,
    /// Nothing was stored: the change opens something, and the application answers this until it is confirmed.
    Unconfirmed(Response),
}

/// Whoever changes the switches with a request, whom the application may ask to confirm before anything opens.
pub(crate) struct Opener<'a> {
    pub(crate) administration: &'a Administration,
    pub(crate) request: &'a Request,
}

/// What the application answers in place of the change from `before` to `after`, if it opens something that `opener`
/// has yet to confirm. Without one, as in the console, nobody is asked.
async fn refusal_to_open(
    opener: Option<&Opener<'_>>,
    before: &McpSettings,
    after: &McpSettings,
) -> laravel::Result<Option<Response>> {
    match opener {
        Some(opener) if after.open_more_than(before) => opener.administration.0.confirm_opening(opener.request).await,
        _ => Ok(None),
    }
}

impl Changes {
    /// Stores the moved switches for every later request, all or none, over what the last change left, and dispatches
    /// [`McpSettingsChanged`](crate::events::McpSettingsChanged) when that changes anything. Where that opens anything,
    /// `opener`, if there is one, has to confirm it.
    pub(crate) async fn store(self, opener: Option<&Opener<'_>>) -> laravel::Result<Outcome> {
        let first_read = OnceLock::new();
        Box::pin(db::transaction_with_attempts(CONFLICT_ATTEMPTS, async |_| {
            let before = McpSettings::held(&first_read).await?;
            let Some(after) = self.over(&before) else {
                return Ok(Outcome::MovedMeanwhile);
            };
            if let Some(refusal) = refusal_to_open(opener, &before, &after).await? {
                return Ok(Outcome::Unconfirmed(refusal));
            }
            after.switch_endpoint().await?;
            if !self.areas.is_empty() {
                after.switch_areas().await?;
            }
            McpSettingsChanged::dispatch_if_changed(before, after).await?;

            Ok(Outcome::Stored)
        }))
        .await
    }

    /// `held` with the moved switches, or none when someone else moved one of them since it was seen.
    fn over(&self, held: &McpSettings) -> Option<McpSettings> {
        let mut after = held.clone();
        if let Some(enabled) = self.enabled {
            after.enabled = enabled.over(held.enabled)?;
        }
        for (name, state) in &self.areas {
            after.areas.insert(name.clone(), state.over(held.state_of(name))?);
        }
        // Only what is switched away from on is kept.
        after.areas.retain(|_, state| *state != AreaState::On);

        Some(after)
    }
}

/// The name the feature store has a flag under.
fn name_of<F: Feature>(_: F) -> &'static str {
    F::NAME
}

/// Whether the feature store keeps the switches where a transaction of the application's database covers them.
fn are_stored_in_this_transaction() -> laravel::Result<bool> {
    let features = &laravel::config().features;
    let is_the_default = match &features.connection {
        Some(connection) => connection == db::default_connection()?.name(),
        None => true,
    };

    Ok(features.store == Store::Database && is_the_default)
}

/// The states in `stored`, those that can't be read switched off.
fn readable(stored: Value, declared: &Areas) -> BTreeMap<String, AreaState> {
    let Value::Object(states) = stored else {
        if stored == UNREADABLE {
            tracing::warn!(
                "The MCP areas' switches were stored once, but can't be read now, so every area is off until they are saved."
            );
        } else {
            tracing::warn!(%stored, "The MCP areas' switches can't be read, so every area is off until they are saved.");
        }
        return all_off(declared);
    };

    states
        .into_iter()
        .map(|(area, state)| {
            let read = AreaState::deserialize(&state).unwrap_or_else(|_| {
                tracing::warn!(%area, %state, "An MCP area's switch can't be read, so the area is off until it is saved.");
                AreaState::Off
            });
            (area, read)
        })
        .collect()
}

fn all_off(declared: &Areas) -> BTreeMap<String, AreaState> {
    declared
        .iter()
        .map(|area| (area.name.to_owned(), AreaState::Off))
        .collect()
}

/// What takes the place of states that were stored once but can't be read now, closing every area until they are saved.
const UNREADABLE: &str = "unreadable";

// Kept as plain JSON, so that any JSON reaches `readable`. The store asks this for states it doesn't have and for
// states it can't read as JSON, and stores what it returns in their place: only where none were ever stored does it
// open every area. Otherwise it answers with a value that closes every area, so that no reader fails, not even one
// that reads every feature at once. It doesn't warn: a reader that loses the race to store the first states asks it,
// too, and then reads what the winner stored.
#[flag(name = "mcp-access_areas")]
async fn area_states() -> laravel::Result<Option<Value>> {
    if feature::active(areas_stored).await? {
        return Ok(Some(Value::from(UNREADABLE)));
    }

    Ok(Some(Value::Object(serde_json::Map::new())))
}

/// Whether area states were stored once, so that states the store can't read are told apart from none at all.
#[flag(name = "mcp-access_areas_stored")]
fn areas_stored() -> bool {
    false
}

/// Tells nothing: every change of the switches writes it first, so that its row is the lock they wait for.
#[flag(name = "mcp-access_changing")]
fn changing() -> bool {
    false
}
