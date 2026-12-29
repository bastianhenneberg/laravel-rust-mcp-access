//! The messages of the package's own errors, as English sentences. Issuing a token fails with the API tokens'
//! messages, too, which their package lists.
//!
//! The English text is the key of its translation in `lang`, which the framework looks up with `lang::get!`.

/// The error under `areas` when a new token would reach none.
pub const AREAS_REQUIRED: &str = "Choose at least one area.";
/// The error under `areas` when a new token would reach an area its holder may not reach or grant, or one switched
/// off.
pub const AREA_CLOSED: &str = "You have no access to this area.";
/// The error under `access` when a new token would write, but its holder may not grant [`WRITE`](crate::WRITE).
pub const WRITE_CLOSED: &str = "You may only give a token read access.";
/// The error under a field whose value doesn't fit the tool's schema, such as text where a number belongs, or
/// under `arguments` when they aren't an object.
pub const ARGUMENTS_UNREADABLE: &str = "The value doesn't fit the tool's schema.";
/// The error under a field of a tool's arguments that the tool doesn't know, as a misspelled or a made-up one.
pub const ARGUMENT_UNKNOWN: &str = "The tool has no such field.";
/// The refusal of a change to MCP's settings, when someone else moved the same switch since it was seen.
pub const SETTINGS_CHANGED: &str = "Someone else changed this setting meanwhile. Nothing was saved.";
