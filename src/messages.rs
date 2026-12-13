//! The messages of the package's own errors, as English sentences. Issuing a token fails with the API tokens'
//! messages, too, which their package lists.

laravel_rust_support::messages! {
    prefix = "mcp_access_";

    /// The error under `areas` when a new token would reach none.
    AREAS_REQUIRED = "Choose at least one area.";
    /// The error under `areas` when a new token would reach an area its holder may not reach or grant, or one switched
    /// off.
    AREA_CLOSED = "You have no access to this area.";
    /// The error under `access` when a new token would write, but its holder may not grant [`WRITE`](crate::WRITE).
    WRITE_CLOSED = "You may only give a token read access.";
    /// The error under a field whose value doesn't fit the tool's schema, such as text where a number belongs, or
    /// under `arguments` when they aren't an object.
    ARGUMENTS_UNREADABLE = "The value doesn't fit the tool's schema.";
}
