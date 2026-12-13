//! The endpoint as an OAuth protected resource: its metadata (RFC 9728) and the challenge that points a client to it,
//! for an application whose clients may also sign in through an authorization server.

use laravel::config::app::App;
use laravel::http::header::{CACHE_CONTROL, WWW_AUTHENTICATE};
use laravel::prelude::*;
use laravel_rust_api_tokens::{Ability, ApiToken, Rejection, UNAUTHENTICATED};
use serde::Serialize;

use crate::{McpArea, WRITE};

/// The authorization server the application names through
/// [`authorized_by`](crate::McpAccessServiceProvider::authorized_by), if any.
#[derive(Debug, Clone, Default)]
pub(crate) struct AuthorizationServer(pub(crate) Option<String>);

/// The endpoint as a resource, the URL a client names when it asks an authorization server for a token
/// (RFC 8707): tokens bound to it work here and nowhere else.
///
/// It is `APP_URL`'s, whatever host a request names, so a
/// request for another host can't make a token bound to that host count.
#[must_use]
pub fn resource() -> String {
    at_app_url("/mcp")
}

/// Where the endpoint's metadata is: RFC 9728 §3.1 puts the resource's path after the well-known name.
fn metadata_url() -> String {
    at_app_url("/.well-known/oauth-protected-resource/mcp")
}

fn at_app_url(path: &str) -> String {
    let config = laravel::config();

    format!("{}{path}", config.section::<App>().url.trim_end_matches('/'))
}

/// The scopes a client asks for to begin with: the abilities of the areas ticked for a new token, to read them. An area a
/// person ticks on purpose, such as the administration's, isn't among them, and neither is [`WRITE`], as MCP asks for the
/// least a client needs (MCP authorization, scope minimization): a client asks for writing when a tool needs it
/// ([`insufficient_scope`]), and for another area by asking for it, where its holder may give it.
fn first_scopes<A: McpArea>() -> impl Iterator<Item = &'static str> {
    A::ALL
        .iter()
        .map(|area| area.ability())
        .filter(Ability::is_preselected)
        .map(|ability| ability.name())
}

#[derive(Debug, Serialize)]
struct Metadata {
    resource: String,
    authorization_servers: [String; 1],
    scopes_supported: Vec<&'static str>,
    bearer_methods_supported: [&'static str; 1],
}

/// `GET /.well-known/oauth-protected-resource/mcp`: who issues tokens for the endpoint and which scopes to ask for, or
/// `404` when the application names no authorization server.
pub(crate) async fn metadata<A: McpArea>(server: Inject<AuthorizationServer>) -> laravel::Result<Response> {
    let Some(issuer) = server.0.clone() else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let metadata = Metadata {
        resource: resource(),
        authorization_servers: [issuer],
        scopes_supported: first_scopes::<A>().chain([WRITE.name()]).collect(),
        bearer_methods_supported: ["header"],
    };

    Ok(Json(metadata)
        .into_response()
        .with_header(CACHE_CONTROL, "public, max-age=3600"))
}

/// The answer to a request the endpoint doesn't let in. With an authorization server, a missing or failing token is
/// told where to get one (RFC 9728 §5.1) and which scopes to ask for, so a client can start signing in by itself.
pub(crate) fn challenge<A: McpArea>(rejection: Rejection, server: &AuthorizationServer) -> laravel::Error {
    if server.0.is_none() {
        return rejection.into_error();
    }
    let pointer = pointer(&metadata_url(), &first_scopes::<A>().collect::<Vec<_>>());
    let challenge = match rejection {
        Rejection::Missing => format!("Bearer {pointer}"),
        Rejection::Invalid => format!(r#"Bearer error="invalid_token", {pointer}"#),
        _ => return rejection.into_error(),
    };

    laravel::abort_with(401, UNAUTHENTICATED).with_header(WWW_AUTHENTICATE, challenge)
}

/// Where a client finds the metadata, and the scopes to ask for first. Without an area ticked for a new token there's
/// nothing to ask for first, and an empty `scope` would be an invalid one.
fn pointer(metadata_url: &str, scopes: &[&str]) -> String {
    if scopes.is_empty() {
        format!(r#"resource_metadata="{metadata_url}""#)
    } else {
        format!(r#"resource_metadata="{metadata_url}", scope="{}""#, scopes.join(" "))
    }
}

/// Whether `token` may ask for [`WRITE`] when a tool needs it: an authorization server bound it to the endpoint, so its
/// client can sign in again (MCP authorization, step-up). A token issued on the pages can't, and keeps what it was
/// given.
pub(crate) fn may_step_up(token: &ApiToken, server: &AuthorizationServer) -> bool {
    server.0.is_some() && token.resource.as_deref() == Some(resource().as_str())
}

/// The `WWW-Authenticate` of a tool call that needs [`WRITE`] (RFC 6750 §3.1): the scopes the token has and writing, so
/// a client that replaces its scopes keeps what it had (MCP authorization, scope challenge).
pub(crate) fn insufficient_scope(token: &ApiToken) -> String {
    let scopes: Vec<&str> = token
        .abilities
        .0
        .iter()
        .map(String::as_str)
        .filter(|name| is_scope_token(name))
        .chain([WRITE.name()])
        .collect();

    format!(
        r#"Bearer error="insufficient_scope", scope="{}", resource_metadata="{}", error_description="{}""#,
        scopes.join(" "),
        metadata_url(),
        NEEDS_WRITE,
    )
}

/// Whether `name` may stand in a `scope` as it is (RFC 6749 §3.3): neither empty nor with a space, quote, backslash
/// or a character beyond visible ASCII.
fn is_scope_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| matches!(byte, 0x21 | 0x23..=0x5b | 0x5d..=0x7e))
}

/// What a client reads when a tool needs [`WRITE`]: in `error_description`, which allows ASCII only, and as the English
/// of [`Notice::NeedsWrite`](crate::Notice::NeedsWrite) in the JSON-RPC error.
pub(crate) const NEEDS_WRITE: &str =
    "This tool changes data, and the token may only read: sign in again and allow mcp:write.";

#[cfg(test)]
mod tests {
    use super::{is_scope_token, pointer};

    #[test]
    fn a_scope_is_named_only_when_there_is_one_to_ask_for() {
        assert_eq!(
            pointer("https://app.example/meta", &["notes", "files"]),
            r#"resource_metadata="https://app.example/meta", scope="notes files""#
        );
        assert_eq!(
            pointer("https://app.example/meta", &[]),
            r#"resource_metadata="https://app.example/meta""#
        );
    }

    #[test]
    fn only_a_name_a_scope_can_hold_goes_into_one() {
        for name in ["notes", "mcp:write", "a!b#[]~"] {
            assert!(is_scope_token(name), "{name}");
        }
        for name in ["", "two words", r#"say"hi"#, r"back\slash", "caf\u{e9}", "tab\there"] {
            assert!(!is_scope_token(name), "{name}");
        }
    }
}
