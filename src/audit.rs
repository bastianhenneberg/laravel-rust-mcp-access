use std::time::Duration;

use laravel::db::Json;
use laravel::feature;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use laravel_rust_support::{REMOVED, SecretNames};

use crate::area::McpHolder;
use crate::entrance::Agent;
use crate::oversight::Holder;
use crate::tool::McpRequest;

/// A call of a tool that does more than [read](crate::Effect::Reads), refused ones included, or a change the
/// application logged from its pages with [`record_from_browser`].
#[model]
pub struct McpAction {
    /// Its key.
    pub id: i64,
    /// What kind of holder the change was made to or by, such as [`USER`](laravel_rust_api_tokens::USER).
    pub holder_type: String,
    /// Which holder of that kind; perhaps gone since.
    pub holder_id: i64,
    /// Their name at the time, readable after they are gone.
    pub holder_name: String,
    /// The tool, such as `users_update`, or the action the application named.
    pub tool: String,
    /// The arguments the tool declares, without secrets, long texts shortened; see
    /// [`Tool::input_schema`](crate::Tool::input_schema).
    pub arguments: Json<Value>,
    /// How it ended.
    pub outcome: Outcome,
    token_id: Option<i64>,
    token_name: Option<String>,
    by_type: Option<String>,
    by_id: Option<i64>,
    by_name: Option<String>,
    agent_principal: Option<String>,
    agent_session: Option<String>,
    /// When.
    pub created_at: Timestamp,
}

/// Where a logged change came from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Origin {
    /// A call through a token.
    Token {
        /// The token, until it is revoked.
        id: Option<i64>,
        /// Its name when it made the call.
        name: String,
    },
    /// A page of the application.
    Browser {
        /// Who made the change.
        by: Holder,
        /// Their name at the time.
        name: String,
    },
    /// An agent, through one of the application's [entrances](crate::McpEntrance).
    Agent {
        /// Whom it acted for, as [`Agent::principal`](crate::Agent::principal) named them.
        principal: String,
        /// Its session, if it named one.
        session: Option<String>,
    },
    /// A page of the application, logged by 0.1 without who made the change.
    Unrecorded,
}

impl McpAction {
    /// Where the change came from.
    #[must_use]
    pub fn origin(&self) -> Origin {
        // A check in the table keeps either the token's columns, or those of who made it in the browser, or the
        // agent's, or none.
        match (&self.by_type, self.by_id, &self.token_name, &self.agent_principal) {
            (Some(kind), Some(id), _, _) => Origin::Browser {
                by: Holder::new(kind, id),
                name: self.by_name.clone().unwrap_or_default(),
            },
            (_, _, Some(name), _) => Origin::Token {
                id: self.token_id,
                name: name.clone(),
            },
            (_, _, _, Some(principal)) => Origin::Agent {
                principal: principal.clone(),
                session: self.agent_session.clone(),
            },
            _ => Origin::Unrecorded,
        }
    }
}

/// How a call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpActionOutcome"))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Outcome {
    /// It did what was asked.
    Done,
    /// The arguments broke a rule.
    Invalid,
    /// The holder may not do it, or the record wasn't found.
    Denied,
    /// Something went wrong.
    Failed,
    /// It stored a suggestion for a person to confirm instead, as the tool
    /// [said](crate::McpRequest::mark_as_suggested).
    Suggested,
}

impl Outcome {
    /// Every outcome, in the order a filter offers them.
    pub const ALL: &'static [Outcome] = &[
        Outcome::Done,
        Outcome::Suggested,
        Outcome::Invalid,
        Outcome::Denied,
        Outcome::Failed,
    ];
}

/// Logs a call of `tool` that `request` made as `holder`, with the token or the agent it came from.
pub(crate) async fn record(
    holder: &impl McpHolder,
    request: &McpRequest,
    tool: &str,
    arguments: &Value,
    outcome: Outcome,
) -> laravel::Result<()> {
    let made = Holder::of(holder)?;
    let token = request.token();
    let agent = request.agent();
    create!(McpAction {
        holder_type: made.kind,
        holder_id: made.id,
        holder_name: holder.holder_name(),
        tool: tool.to_owned(),
        arguments: Json(arguments.clone()),
        outcome,
        token_id: token.map(|token| token.id),
        token_name: token.map(|token| token.name.clone()),
        agent_principal: agent.map(|agent| kept(agent.principal(), Agent::LONGEST_PRINCIPAL)),
        agent_session: agent
            .and_then(Agent::session)
            .map(|session| kept(session, Agent::LONGEST_SESSION)),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    Ok(())
}

/// `text` as the log keeps an agent's names: its first `longest` characters.
fn kept(text: &str, longest: usize) -> String {
    text.chars().take(longest).collect()
}

/// Logs a change made in the browser to `holder`, such as setting up a service account or issuing it a token, as
/// `action` with `arguments`, under the name of `by`, who made it.
///
/// Whoever reads the log then sees what happened to an account that otherwise only acts through tokens. The log keeps
/// `arguments` as it keeps a tool's: without the fields named as secrets, the shared ones and those of
/// [`secret_fields`](crate::McpAccessServiceProvider::secret_fields), at any depth, long texts shortened and all of it
/// at most 4 KiB. Without a schema, nothing else is known to be secret: keep other secrets out of `arguments`. While
/// MCP is [switched off](crate::endpoint) it writes nothing: the package records nothing then.
///
/// Call it in the transaction that makes the change, so that both are stored or neither is.
///
/// # Errors
///
/// When the entry can't be written, or a holder's key doesn't fit a signed 64-bit integer.
pub async fn record_from_browser(
    by: &impl McpHolder,
    holder: &impl McpHolder,
    action: &str,
    arguments: Value,
) -> laravel::Result<()> {
    if !feature::active(crate::endpoint).await? {
        return Ok(());
    }
    let made_by = Holder::of(by)?;
    let secrets = laravel::resolve::<SecretFields>().await?;
    create!(McpAction {
        holder_type: holder.holder_kind(),
        holder_id: Holder::of(holder)?.id,
        holder_name: holder.holder_name(),
        tool: action.to_owned(),
        arguments: Json(loggable_without_schema(&arguments, &secrets)),
        outcome: Outcome::Done,
        by_type: Some(made_by.kind),
        by_id: Some(made_by.id),
        by_name: Some(by.holder_name()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    Ok(())
}

/// How long the log keeps its entries, and when each day `mcp-access:prune` deletes older ones.
#[derive(Clone, Debug)]
pub(crate) struct LogKeeping {
    pub(crate) keep_for: Duration,
    pub(crate) prune_at: String,
}

impl Default for LogKeeping {
    fn default() -> Self {
        Self {
            keep_for: Duration::from_hours(365 * 24),
            prune_at: "03:41".to_owned(),
        }
    }
}

/// Deletes the log's entries from before `before`. `mcp-access:prune` calls it every day with the time the log keeps
/// them for; call it yourself only to delete more.
///
/// # Errors
///
/// When the entries can't be deleted.
pub async fn prune(before: Timestamp) -> laravel::Result<u64> {
    McpAction::query()
        .filter(McpAction::created_at.lt(before))
        .delete()
        .await
}

/// Names of fields an application keeps out of the MCP log besides the ones every application does.
///
/// They match parts of a field's name without regard to case, as Rails' `filter_parameters` does, and are given to
/// [`McpAccessServiceProvider::secret_fields`](crate::McpAccessServiceProvider::secret_fields).
///
/// A tool adds the names of its own secret arguments with [`Tool::secret_arguments`](crate::Tool::secret_arguments):
/// those match whole names.
#[derive(Clone, Debug, Default)]
pub(crate) struct SecretFields {
    names: SecretNames,
    arguments: &'static [&'static str],
}

impl SecretFields {
    pub(crate) fn new(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            names: SecretNames::default().also(names),
            arguments: &[],
        }
    }

    /// These secret fields, and a tool's own secret `arguments`.
    pub(crate) fn and_arguments(&self, arguments: &'static [&'static str]) -> Self {
        Self {
            names: self.names.clone(),
            arguments,
        }
    }

    /// Whether the field `name` is a secret: by the shared list and the application's, or as one of the tool's own
    /// arguments, by its whole name read as the shared list reads names, in any case and with `-` and `.` as `_`.
    fn hide(&self, name: &str) -> bool {
        self.names.is_secret(name) || self.arguments.iter().any(|argument| same_name(argument, name))
    }
}

fn same_name(one: &str, other: &str) -> bool {
    let read = |name: &str| name.to_lowercase().replace(['-', '.'], "_");

    read(one) == read(other)
}

/// The longest text kept as it is, in characters.
const LONGEST_TEXT: usize = 200;

/// The most an entry keeps of the arguments, in bytes.
const LARGEST_ENTRY: usize = 4 * 1024;

/// The arguments as the log keeps them. Only the fields the tool's schema declares, those of an enum's variants
/// included: a field the tool ignores would read as if it had been used, such as an email address a tool never changes.
/// Secrets are removed, also a field the schema marks `writeOnly`, long texts shortened, and anything still larger than
/// [`LARGEST_ENTRY`] is replaced by a note of its size, so a client can't fill the log.
pub(crate) fn loggable(schema: &serde_json::Map<String, Value>, arguments: &Value, secrets: &SecretFields) -> Value {
    let root = Value::Object(schema.clone());
    let schema = Schema { root: &root };
    let kept: serde_json::Map<String, Value> = arguments
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| schema.names(&[&root], name))
        .map(|(name, value)| {
            let field = schema.property(&[&root], name);
            let secret = secrets.hide(name) || schema.is_write_only(&field);
            (name.clone(), shortened(value, secret, secrets, &schema, &field))
        })
        .collect();

    within_size(Value::Object(kept))
}

/// The arguments of a change made in the browser as the log keeps them: as a tool's, but with no schema to say which
/// fields there are or which of them are `writeOnly`, so only the names of secrets count.
fn loggable_without_schema(arguments: &Value, secrets: &SecretFields) -> Value {
    within_size(shortened(
        arguments,
        false,
        secrets,
        &Schema { root: &Value::Null },
        &[],
    ))
}

/// `kept`, or a note of its size when it is larger than [`LARGEST_ENTRY`], so a client can't fill the log.
fn within_size(kept: Value) -> Value {
    let size = kept.to_string().len();
    if size > LARGEST_ENTRY {
        return json!({ "[too large]": format!("{size} bytes") });
    }

    kept
}

/// A tool's input schema, read along the arguments: which schemas a value at some depth may follow, whatever the
/// schema nests, combines (`anyOf`, `oneOf`, `allOf`) or refers to (`$ref`) on the way.
struct Schema<'a> {
    root: &'a Value,
}

impl<'a> Schema<'a> {
    /// How deep `$ref` and the combinations are followed: a recursive type refers to itself.
    const DEEPEST: usize = 16;

    /// The schemas of the field `name` of a value that follows `schemas`: the one `properties` names it with, else
    /// `additionalProperties`, as for the values of a map. Each of `patternProperties` counts for every name, as its
    /// pattern isn't matched here: a `writeOnly` there hides more fields, never fewer.
    fn property(&self, schemas: &[&'a Value], name: &str) -> Vec<&'a Value> {
        self.branches(schemas)
            .into_iter()
            .flat_map(|schema| {
                let named = schema.get("properties").and_then(|properties| properties.get(name));
                let other = named.is_none().then(|| schema.get("additionalProperties")).flatten();
                let patterned = schema
                    .get("patternProperties")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flat_map(|patterns| patterns.values());
                named
                    .into_iter()
                    .chain(other.filter(|other| other.is_object()))
                    .chain(patterned)
            })
            .collect()
    }

    /// Whether one of `schemas` names the field `name` in its `properties`: a field of a record, not a key of a map.
    fn names(&self, schemas: &[&'a Value], name: &str) -> bool {
        self.branches(schemas).into_iter().any(|schema| {
            schema
                .get("properties")
                .and_then(|properties| properties.get(name))
                .is_some()
        })
    }

    /// The schemas of the items of a list that follows `schemas`.
    fn items(&self, schemas: &[&'a Value]) -> Vec<&'a Value> {
        self.branches(schemas)
            .into_iter()
            .flat_map(|schema| {
                let items = schema.get("items").into_iter().filter(|items| items.is_object());
                let tuple = schema
                    .get("prefixItems")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten();
                items.chain(tuple)
            })
            .collect()
    }

    /// Whether one of `schemas` marks its value `writeOnly`, such as a password a client sends and never reads (JSON
    /// Schema Validation §9.4).
    fn is_write_only(&self, schemas: &[&'a Value]) -> bool {
        self.branches(schemas)
            .into_iter()
            .any(|schema| schema.get("writeOnly").and_then(Value::as_bool) == Some(true))
    }

    /// `schemas`, with the schemas they refer to and combine.
    fn branches(&self, schemas: &[&'a Value]) -> Vec<&'a Value> {
        let mut found = Vec::new();
        for schema in schemas {
            self.gather(schema, Self::DEEPEST, &mut found);
        }

        found
    }

    fn gather(&self, schema: &'a Value, depth: usize, found: &mut Vec<&'a Value>) {
        if depth == 0 {
            return;
        }
        found.push(schema);
        if let Some(referred) = schema
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|reference| self.referred(reference))
        {
            self.gather(referred, depth - 1, found);
        }
        for combined in ["anyOf", "oneOf", "allOf"] {
            for branch in schema.get(combined).and_then(Value::as_array).into_iter().flatten() {
                self.gather(branch, depth - 1, found);
            }
        }
    }

    /// The schema `reference` points to within the tool's schema, such as `#/$defs/Account`.
    fn referred(&self, reference: &str) -> Option<&'a Value> {
        self.root.pointer(reference.strip_prefix('#')?)
    }
}

// Within a secret, only `true`, `false` and `null` stay: a switch such as `password_reset` is never secret itself, and
// the log should still tell whether it went on or off. So do the names of the fields its schema names; any other key,
// such as a map's, which may be an address or a code itself, is numbered instead.
fn shortened(value: &Value, secret: bool, secrets: &SecretFields, schema: &Schema<'_>, follows: &[&Value]) -> Value {
    match value {
        Value::String(_) | Value::Number(_) if secret => Value::String(REMOVED.to_owned()),
        Value::Object(fields) => {
            let mut unnamed = 0;
            let mut kept = serde_json::Map::new();
            for (name, value) in fields {
                let field = schema.property(follows, name);
                let field_is_secret = secret || secrets.hide(name) || schema.is_write_only(&field);
                let shown_name = if secret && !schema.names(follows, name) {
                    unnamed += 1;
                    format!("{REMOVED} {unnamed}")
                } else {
                    without_nul(name)
                };
                kept.insert(shown_name, shortened(value, field_is_secret, secrets, schema, &field));
            }
            Value::Object(kept)
        }
        Value::Array(items) => {
            let item = schema.items(follows);
            Value::Array(
                items
                    .iter()
                    .map(|value| shortened(value, secret, secrets, schema, &item))
                    .collect(),
            )
        }
        Value::String(text) if text.chars().count() > LONGEST_TEXT => {
            let kept: String = text.chars().take(LONGEST_TEXT).collect();
            let more = text.chars().count() - LONGEST_TEXT;
            Value::String(without_nul(&format!("{kept}… [{more} more characters]")))
        }
        Value::String(text) => Value::String(without_nul(text)),
        other => other.clone(),
    }
}

/// Postgres keeps no NUL in JSON and would refuse the whole entry, so the log shows it as the replacement character.
fn without_nul(text: &str) -> String {
    text.replace('\0', "\u{fffd}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Agent, SecretFields, kept, loggable};

    #[test]
    fn the_log_keeps_the_first_characters_of_an_agents_names() {
        assert_eq!(kept(&"ä".repeat(300), Agent::LONGEST_PRINCIPAL), "ä".repeat(256));
        assert_eq!(kept("job:42", Agent::LONGEST_PRINCIPAL), "job:42");
    }

    #[test]
    fn long_texts_are_shortened_and_a_large_entry_becomes_its_size() {
        let schema = json!({ "properties": { "body": {}, "tags": {} } })
            .as_object()
            .cloned()
            .unwrap();

        let logged = loggable(
            &schema,
            &json!({ "body": "x".repeat(250), "tags": ["a"] }),
            &SecretFields::default(),
        );
        assert_eq!(
            logged,
            json!({ "body": format!("{}… [50 more characters]", "x".repeat(200)), "tags": ["a"] })
        );

        let tags: Vec<String> = (0..500).map(|tag| format!("tag {tag}")).collect();
        let logged = loggable(
            &schema,
            &json!({ "body": "Milk", "tags": tags }),
            &SecretFields::default(),
        );
        assert_eq!(
            logged.as_object().map(|entry| entry.contains_key("[too large]")),
            Some(true)
        );
    }

    #[test]
    fn the_fields_of_an_enums_variants_are_kept_and_their_secrets_removed() {
        // As `schema::<T>()` writes a tagged enum, one variant of its own and one by reference.
        let schema = json!({
            "type": "object",
            "properties": { "note": { "type": "integer" } },
            "oneOf": [
                { "properties": { "kind": { "const": "text" }, "body": { "type": "string" } } },
                { "$ref": "#/$defs/Locked" },
            ],
            "$defs": { "Locked": { "properties": {
                "kind": { "const": "locked" },
                "phrase": { "type": "string", "writeOnly": true },
                "pin": { "type": "string" },
            } } },
        })
        .as_object()
        .cloned()
        .unwrap();
        let logged = |arguments| loggable(&schema, &arguments, &SecretFields::default());

        assert_eq!(
            logged(json!({ "note": 5, "kind": "text", "body": "Milk", "color": "red" })),
            json!({ "note": 5, "kind": "text", "body": "Milk" })
        );
        assert_eq!(
            logged(json!({ "note": 5, "kind": "locked", "phrase": "open sesame", "pin": "1234" })),
            json!({ "note": 5, "kind": "locked", "phrase": "[removed]", "pin": "[removed]" })
        );
    }

    #[test]
    fn secrets_vanish_while_a_switch_named_like_one_stays_readable() {
        let schema = json!({ "properties": {
            "password": {}, "API_KEY": {}, "password_reset": {}, "keyboard": {}, "login": {}, "user": {},
            "apikey": {}, "oneTimeCode": {}, "otp": {}, "pin": {}, "pinned": {}, "credentials": {}, "cookie": {},
            "session_id": {}, "country": {}, "passwd": {}, "pwd": {}, "passphrase": {}, "bearer": {}, "jwt": {},
            "cvv": {}, "ssn": {}, "session": {}, "session_count": {}, "signature": {}, "private_key_pem": {},
        } })
        .as_object()
        .cloned()
        .unwrap();

        let logged = loggable(
            &schema,
            &json!({
                "password": "hunter22",
                "API_KEY": "sk-123",
                "password_reset": false,
                "keyboard": "de",
                "login": { "token": 123_456, "secret": { "value": "abc", "kept": true }, "name": "Ada" },
                "user": { "recovery_codes": ["a"], "client_secret": ["one", "two"] },
                "apikey": "sk-456",
                "oneTimeCode": "123456",
                "otp": 654_321,
                "pin": "0000",
                "pinned": true,
                "credentials": { "user": "ada", "pass": "x" },
                "cookie": "laravel_session=abc",
                "session_id": "abc",
                "country": "DE",
                "passwd": "a",
                "pwd": "b",
                "passphrase": "c",
                "bearer": "d",
                "jwt": "e",
                "cvv": 123,
                "ssn": "f",
                "session": "g",
                "session_count": 3,
                "signature": "h",
                "private_key_pem": "i",
            }),
            &SecretFields::default(),
        );

        assert_eq!(
            logged,
            json!({
                "password": "[removed]",
                "API_KEY": "[removed]",
                "password_reset": false,
                "keyboard": "de",
                "login": {
                    "token": "[removed]",
                    "secret": { "[removed] 1": "[removed]", "[removed] 2": true },
                    "name": "Ada",
                },
                "user": { "recovery_codes": ["[removed]"], "client_secret": ["[removed]", "[removed]"] },
                "apikey": "[removed]",
                "oneTimeCode": "[removed]",
                "otp": "[removed]",
                "pin": "[removed]",
                "pinned": true,
                "credentials": { "[removed] 1": "[removed]", "[removed] 2": "[removed]" },
                "cookie": "[removed]",
                "session_id": "[removed]",
                "country": "DE",
                "passwd": "[removed]",
                "pwd": "[removed]",
                "passphrase": "[removed]",
                "bearer": "[removed]",
                "jwt": "[removed]",
                "cvv": "[removed]",
                "ssn": "[removed]",
                "session": "[removed]",
                "session_count": "[removed]",
                "signature": "[removed]",
                "private_key_pem": "[removed]",
            })
        );
    }

    #[test]
    fn names_that_only_look_like_a_secret_stay_readable() {
        let names = [
            "zip_code",
            "postal_code",
            "countryCode",
            "status_code",
            "primary_key",
            "sortKey",
            "cache_key",
            "key_id",
            "monkey",
            "hotkey",
            "keywords",
            "spinner",
        ];
        let schema = json!({ "properties": names.iter().map(|name| ((*name).to_owned(), json!({}))).collect::<serde_json::Map<_, _>>() }).as_object().cloned().unwrap();
        let arguments: serde_json::Map<_, _> = names.iter().map(|name| ((*name).to_owned(), json!("kept"))).collect();
        let arguments = serde_json::Value::Object(arguments);

        assert_eq!(loggable(&schema, &arguments, &SecretFields::default()), arguments);
    }

    #[test]
    fn an_application_keeps_its_own_secrets_out_too() {
        let schema = json!({ "properties": { "IBAN": {}, "card_number": {}, "name": {} } })
            .as_object()
            .cloned()
            .unwrap();
        let secrets = SecretFields::new(["iban", "card"]);

        let logged = loggable(
            &schema,
            &json!({ "IBAN": "DE02 1203 0000 0000 2020 51", "card_number": 4_111, "name": "Ada" }),
            &secrets,
        );

        assert_eq!(
            logged,
            json!({ "IBAN": "[removed]", "card_number": "[removed]", "name": "Ada" })
        );
    }

    #[test]
    fn a_tools_own_secret_arguments_and_write_only_fields_vanish_by_their_whole_names() {
        let schema = json!({ "properties": {
            "account": {}, "accounts_count": {}, "reminder": { "type": "string", "writeOnly": true },
            "label": { "writeOnly": false }, "note": {},
        } })
        .as_object()
        .cloned()
        .unwrap();
        let secrets = SecretFields::default().and_arguments(&["account"]);

        let logged = loggable(
            &schema,
            &json!({
                "account": "DE02 1203", "accounts_count": 2, "reminder": "Call Bob", "label": "Home",
                "note": { "account": "AT61 1904" },
            }),
            &secrets,
        );

        assert_eq!(
            logged,
            json!({
                "account": "[removed]", "accounts_count": 2, "reminder": "[removed]", "label": "Home",
                "note": { "account": "[removed]" },
            })
        );
    }

    #[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
    struct Transfer {
        to: Account,
        from: Option<Account>,
        copies: Vec<Account>,
        by_name: std::collections::BTreeMap<String, Account>,
    }

    #[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
    struct Account {
        holder: String,
        #[expect(dead_code, reason = "only its schema counts, which marks it writeOnly")]
        #[serde(default, skip_serializing)]
        reminder: Option<String>,
    }

    #[test]
    fn a_write_only_field_vanishes_at_any_depth_of_the_arguments() {
        let account = json!({ "holder": "Ada", "reminder": "Call Bob" });
        let logged = loggable(
            &crate::schema::<Transfer>(),
            &json!({ "to": account, "from": account, "copies": [account, account], "by_name": { "main": account } }),
            &SecretFields::default(),
        );

        let account = json!({ "holder": "Ada", "reminder": "[removed]" });
        assert_eq!(
            logged,
            json!({ "to": account, "from": account, "copies": [account, account], "by_name": { "main": account } })
        );
    }

    #[test]
    fn a_write_only_field_vanishes_behind_a_reference() {
        let schema = json!({
            "properties": {
                "to": { "$ref": "#/$defs/Account" },
                "via": { "anyOf": [{ "$ref": "#/$defs/Account" }, { "type": "null" }] },
                "tagged": { "patternProperties": { "^x-": { "$ref": "#/$defs/Account" } } },
            },
            "$defs": { "Account": { "properties": { "holder": {}, "reminder": { "writeOnly": true }, "next": { "$ref": "#/$defs/Account" } } } },
        })
        .as_object()
        .cloned()
        .unwrap();

        let logged = loggable(
            &schema,
            &json!({
                "to": { "holder": "Ada", "reminder": "Call Bob", "next": { "holder": "Bob", "reminder": "Call Ada" } },
                "via": { "holder": "Cy", "reminder": "Call Dee" },
                "tagged": { "x-home": { "holder": "Eve", "reminder": "Call Fay" } },
            }),
            &SecretFields::default(),
        );

        assert_eq!(
            logged,
            json!({
                "to": { "holder": "Ada", "reminder": "[removed]", "next": { "holder": "Bob", "reminder": "[removed]" } },
                "via": { "holder": "Cy", "reminder": "[removed]" },
                "tagged": { "x-home": { "holder": "Eve", "reminder": "[removed]" } },
            })
        );
    }

    #[test]
    fn a_tools_own_secret_argument_is_read_as_the_shared_list_reads_names() {
        let schema = json!({ "properties": { "note": {} } }).as_object().cloned().unwrap();
        let secrets = SecretFields::default().and_arguments(&["bank_account"]);

        let logged = loggable(
            &schema,
            &json!({ "note": {
                "bank_account": "DE02", "BANK_ACCOUNT": "DE03", "Bank-Account": "DE04", "bank.account": "DE05",
                "bank_accounts": "two",
            } }),
            &secrets,
        );

        assert_eq!(
            logged,
            json!({ "note": {
                "bank_account": "[removed]", "BANK_ACCOUNT": "[removed]", "Bank-Account": "[removed]",
                "bank.account": "[removed]", "bank_accounts": "two",
            } })
        );
    }

    #[test]
    fn within_a_secret_only_the_fields_its_schema_names_keep_their_names() {
        let schema = json!({ "properties": {
            "codes": { "type": "object", "writeOnly": true, "additionalProperties": { "type": "string" } },
            "login": { "writeOnly": true, "properties": { "user": {}, "password": {} } },
            "tokens": {},
        } })
        .as_object()
        .cloned()
        .unwrap();

        let logged = loggable(
            &schema,
            &json!({
                "codes": { "ada@example.com": "1234", "bob@example.com": { "pin": "5678", "active": true } },
                "login": { "user": "ada", "password": "secret", "ada@example.com": "x" },
                "tokens": { "ada@example.com": "tok_1" },
            }),
            &SecretFields::new(["token"]),
        );

        assert_eq!(
            logged,
            json!({
                "codes": {
                    "[removed] 1": "[removed]",
                    "[removed] 2": { "[removed] 1": "[removed]", "[removed] 2": true },
                },
                "login": { "user": "[removed]", "password": "[removed]", "[removed] 1": "[removed]" },
                "tokens": { "[removed] 1": "[removed]" },
            })
        );
    }

    #[test]
    fn a_nul_is_kept_as_the_replacement_character() {
        let schema = json!({ "properties": { "name": {}, "fields": {} } })
            .as_object()
            .cloned()
            .unwrap();

        let logged = loggable(
            &schema,
            &json!({ "name": "a\u{0}b", "fields": { "x\u{0}": "y\u{0}" } }),
            &SecretFields::default(),
        );
        assert_eq!(
            logged,
            json!({ "name": "a\u{fffd}b", "fields": { "x\u{fffd}": "y\u{fffd}" } })
        );
    }
}
