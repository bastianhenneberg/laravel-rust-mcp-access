use std::time::Duration;

use laravel::db::Json;
use laravel::feature;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use laravel_rust_api_tokens::ApiToken;

use crate::area::McpHolder;
use crate::oversight::Holder;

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
    /// The arguments the tool declares, without secrets, long texts shortened; see [`Tool::input_schema`](crate::Tool::input_schema).
    pub arguments: Json<Value>,
    /// How it ended.
    pub outcome: Outcome,
    token_id: Option<i64>,
    token_name: Option<String>,
    by_type: Option<String>,
    by_id: Option<i64>,
    by_name: Option<String>,
    /// When.
    pub created_at: Timestamp,
}

/// Where a logged change came from.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// A page of the application, logged by 0.1 without who made the change.
    Unrecorded,
}

impl McpAction {
    /// Where the change came from.
    #[must_use]
    pub fn origin(&self) -> Origin {
        // A check in the table keeps either the token's columns, or those of who made it in the browser, or none...
        match (&self.by_type, self.by_id, &self.token_name) {
            (Some(kind), Some(id), _) => Origin::Browser {
                by: Holder::new(kind, id),
                name: self.by_name.clone().unwrap_or_default(),
            },
            (_, _, Some(name)) => Origin::Token {
                id: self.token_id,
                name: name.clone(),
            },
            _ => Origin::Unrecorded,
        }
    }
}

/// How a call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "McpActionOutcome"))]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It did what was asked.
    Done,
    /// The arguments broke a rule.
    Invalid,
    /// The holder may not do it, or the record wasn't found.
    Denied,
    /// Something went wrong.
    Failed,
}

impl Outcome {
    /// Every outcome, in the order a filter offers them.
    pub const ALL: &'static [Outcome] = &[Outcome::Done, Outcome::Invalid, Outcome::Denied, Outcome::Failed];
}

pub(crate) async fn record(
    holder: &impl McpHolder,
    token: &ApiToken,
    tool: &str,
    arguments: &Value,
    outcome: Outcome,
) -> laravel::Result<()> {
    create!(McpAction {
        holder_type: token.holder_type.clone(),
        holder_id: token.holder_id,
        holder_name: holder.holder_name(),
        tool: tool.to_owned(),
        arguments: Json(arguments.clone()),
        outcome,
        token_id: Some(token.id),
        token_name: Some(token.name.clone()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    Ok(())
}

/// Logs a change made in the browser to `holder`, such as setting up a service account or issuing it a token, as
/// `action` with `arguments`, under the name of `by`, who made it.
///
/// Whoever reads the log then sees what happened to an account that otherwise only acts through tokens. Keep secrets
/// out of `arguments`. While MCP is [switched off](crate::endpoint) it writes nothing: the package records nothing
/// then.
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
    create!(McpAction {
        holder_type: holder.holder_kind(),
        holder_id: Holder::of(holder)?.id,
        holder_name: holder.holder_name(),
        tool: action.to_owned(),
        arguments: Json(arguments),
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

/// Parts of a field's name that mark it as a secret wherever they appear, compared without regard to case. After
/// Rails' `filter_parameters` and the OWASP Logging Cheat Sheet's data to exclude: passwords, keys, tokens,
/// credentials and certificates.
const SECRET_PARTS: [&str; 10] = [
    "passw",
    "passphrase",
    "secret",
    "token",
    "crypt",
    "credential",
    "authorization",
    "bearer",
    "cookie",
    "certificate",
];

/// Words that mark a field as a secret only as a whole word of its name, so that `pinned` or `assault` stay readable.
const SECRET_WORDS: [&str; 13] = [
    "pwd", "apikey", "otp", "totp", "pin", "jwt", "salt", "ssn", "cvv", "cvc", "sid", "dsn", "mnemonic",
];

/// Last words that mark a field as a secret, as in `api_key`, `privateKey` or `recovery_codes`, unless the word before
/// is one of [`NOT_SECRET_BEFORE`].
const SECRET_LAST_WORDS: [&str; 4] = ["key", "keys", "code", "codes"];

/// Words before a last word of [`SECRET_LAST_WORDS`] that name something nobody keeps secret, such as `primary_key`
/// or `zip_code`.
const NOT_SECRET_BEFORE: [&str; 17] = [
    "primary",
    "foreign",
    "sort",
    "cache",
    "idempotency",
    "partition",
    "zip",
    "postal",
    "country",
    "status",
    "error",
    "language",
    "currency",
    "area",
    "response",
    "exit",
    "color",
];

/// Names of fields an application keeps out of the MCP log besides the ones every application does.
///
/// They match parts of a field's name without regard to case, as Rails' `filter_parameters` does, and are given to
/// [`McpAccessServiceProvider::secret_fields`](crate::McpAccessServiceProvider::secret_fields).
#[derive(Clone, Debug, Default)]
pub struct SecretFields(Vec<String>);

impl SecretFields {
    pub(crate) fn new(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self(names.into_iter().map(|name| name.into().to_lowercase()).collect())
    }

    fn hide(&self, name: &str) -> bool {
        let lower = name.to_lowercase();
        if SECRET_PARTS.iter().any(|part| lower.contains(part)) || self.0.iter().any(|part| lower.contains(part)) {
            return true;
        }

        let words: Vec<String> = words(name).collect();
        if words.iter().any(|word| SECRET_WORDS.contains(&word.as_str())) {
            return true;
        }
        // A session is secret by its id, as `session` or `session_id`, while `session_count` only counts them...
        let (last, before) = match words.as_slice() {
            [.., before, last] => (last.as_str(), Some(before.as_str())),
            [last] => (last.as_str(), None),
            [] => return false,
        };
        match (before, last) {
            (_, "session") | (Some("session"), "id" | "key") => true,
            (before, last) if SECRET_LAST_WORDS.contains(&last) => {
                !before.is_some_and(|before| NOT_SECRET_BEFORE.contains(&before))
            }
            _ => false,
        }
    }
}

/// The longest text kept as it is, in characters.
const LONGEST_TEXT: usize = 200;

/// The most an entry keeps of the arguments, in bytes.
const LARGEST_ENTRY: usize = 4 * 1024;

/// The arguments as the log keeps them. Only the fields the tool's schema declares: a field the tool ignores would
/// read as if it had been used, such as an email address a tool never changes. Secrets are removed, long texts
/// shortened, and anything still larger than [`LARGEST_ENTRY`] is replaced by a note of its size, so a client
/// can't fill the log.
pub(crate) fn loggable(schema: &serde_json::Map<String, Value>, arguments: &Value, secrets: &SecretFields) -> Value {
    let declared = schema.get("properties").and_then(Value::as_object);
    let kept: serde_json::Map<String, Value> = arguments
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| declared.is_some_and(|declared| declared.contains_key(*name)))
        .map(|(name, value)| (name.clone(), shortened(value, secrets.hide(name), secrets)))
        .collect();
    let kept = Value::Object(kept);

    let size = kept.to_string().len();
    if size > LARGEST_ENTRY {
        return json!({ "[too large]": format!("{size} bytes") });
    }

    kept
}

/// The words of a field's name, in lower case: split at anything but letters and digits, and where a capital follows
/// a small letter, as in `oneTimeCode`.
fn words(name: &str) -> impl Iterator<Item = String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for character in name.chars() {
        let starts_word = !character.is_alphanumeric() || (character.is_uppercase() && previous_lower);
        if starts_word && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        if character.is_alphanumeric() {
            current.extend(character.to_lowercase());
        }
        previous_lower = character.is_lowercase();
    }
    words.push(current);

    words.into_iter().filter(|word| !word.is_empty())
}

// Within a secret, only `true`, `false` and `null` stay: a switch such as `password_reset` is never secret itself, and
// the log should still tell whether it went on or off...
fn shortened(value: &Value, secret: bool, secrets: &SecretFields) -> Value {
    match value {
        Value::String(_) | Value::Number(_) if secret => Value::String("[removed]".to_owned()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, value)| {
                    (
                        without_nul(name),
                        shortened(value, secret || secrets.hide(name), secrets),
                    )
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|item| shortened(item, secret, secrets)).collect()),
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

    use super::{SecretFields, loggable};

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
    fn secrets_vanish_while_a_switch_named_like_one_stays_readable() {
        let schema = json!({ "properties": {
            "password": {}, "API_KEY": {}, "password_reset": {}, "keyboard": {}, "login": {}, "user": {},
            "apikey": {}, "oneTimeCode": {}, "otp": {}, "pin": {}, "pinned": {}, "credentials": {}, "cookie": {},
            "session_id": {}, "country": {}, "passwd": {}, "pwd": {}, "passphrase": {}, "bearer": {}, "jwt": {},
            "cvv": {}, "ssn": {}, "session": {},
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
                "login": { "token": "[removed]", "secret": { "value": "[removed]", "kept": true }, "name": "Ada" },
                "user": { "recovery_codes": ["[removed]"], "client_secret": ["[removed]", "[removed]"] },
                "apikey": "[removed]",
                "oneTimeCode": "[removed]",
                "otp": "[removed]",
                "pin": "[removed]",
                "pinned": true,
                "credentials": { "user": "[removed]", "pass": "[removed]" },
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
            })
        );
    }

    #[test]
    fn names_that_only_look_like_a_secret_stay_readable() {
        let names = [
            "session_count",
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
