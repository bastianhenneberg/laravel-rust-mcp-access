//! The endpoint as an OAuth protected resource: its metadata (RFC 9728) and the challenge that points a client to it,
//! for an application whose clients may also sign in through an authorization server.

use laravel::http::header::{CACHE_CONTROL, WWW_AUTHENTICATE};
use laravel::prelude::*;
use laravel_rust_api_tokens::{Ability, Rejection, UNAUTHENTICATED};
use serde::Serialize;

use crate::{McpArea, WRITE};

/// The authorization server the application names through
/// [`authorized_by`](crate::McpAccessServiceProvider::authorized_by), if any.
#[derive(Debug, Clone, Default)]
pub(crate) struct AuthorizationServer(pub(crate) Option<String>);

/// The endpoint as a resource, the URL a client names when it asks an authorization server for a token
/// (RFC 8707): tokens bound to it work here and nowhere else.
#[must_use]
pub fn resource() -> String {
    laravel::url::to("/mcp")
}

/// Where the endpoint's metadata is: RFC 9728 §3.1 puts the resource's path after the well-known name.
fn metadata_url() -> String {
    laravel::url::to("/.well-known/oauth-protected-resource/mcp")
}

/// The scopes a client asks for to begin with: the abilities of the areas ticked for a new token, and [`WRITE`]. An area
/// a person ticks on purpose, such as the administration's, isn't among them, as MCP asks for the least a client needs
/// (MCP authorization, scope minimization); a client that asks for it still gets it where its holder may give it.
fn scopes<A: McpArea>() -> Vec<&'static str> {
    A::ALL
        .iter()
        .map(|area| area.ability())
        .filter(Ability::is_preselected)
        .chain([WRITE])
        .map(|ability| ability.name())
        .collect()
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
        scopes_supported: scopes::<A>(),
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
    let pointer = format!(
        r#"resource_metadata="{}", scope="{}""#,
        metadata_url(),
        scopes::<A>().join(" ")
    );
    let challenge = match rejection {
        Rejection::Missing => format!("Bearer {pointer}"),
        Rejection::Invalid => format!(r#"Bearer error="invalid_token", {pointer}"#),
        _ => return rejection.into_error(),
    };

    laravel::abort_with(401, UNAUTHENTICATED).with_header(WWW_AUTHENTICATE, challenge)
}
