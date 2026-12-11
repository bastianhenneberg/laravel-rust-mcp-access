//! The hosts the endpoint answers for. A page on another site can point that site's name at the machine the endpoint
//! runs on (DNS rebinding); the browser then calls the endpoint as that site, with its own origin, and names that
//! site in `Host`. The endpoint refuses such a host in every environment, also where the framework's `TrustHosts`
//! checks none, as on a developer's machine.

use laravel::axum::http::header::HOST;
use laravel::axum::http::uri::Authority;
use laravel::axum::http::{HeaderMap, Uri};

/// The hosts every request may name: the machine itself.
const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// The hosts besides the application's own and the loopback ones that requests may name, as
/// [`trust_hosts`](crate::McpAccessServiceProvider::trust_hosts) sets them.
#[derive(Debug, Clone, Default)]
pub(crate) struct TrustedHosts(Vec<String>);

impl TrustedHosts {
    pub(crate) fn new(hosts: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self(hosts.into_iter().map(|host| bare(&host.into())).collect())
    }

    /// Whether a request with `headers` to `uri` names the host of `app_url`, a loopback one or a trusted one: in its
    /// `Host` header, or without one in its authority, as HTTP/2 sends it. The port doesn't count. A `Host` sent
    /// twice, or one that names no host, names none of them; a forwarded host doesn't count, as anyone may send one.
    pub(crate) fn admit(&self, headers: &HeaderMap, uri: &Uri, app_url: &str) -> bool {
        let Some(named) = named_host(headers, uri) else {
            return false;
        };
        let own = app_url.parse::<Uri>().ok().and_then(|url| url.host().map(bare));

        LOOPBACK.contains(&named.as_str())
            || own.is_some_and(|own| own == named)
            || self.0.iter().any(|trusted| covers(trusted, &named))
    }
}

/// The host a request names, without its port and in lower case.
fn named_host(headers: &HeaderMap, uri: &Uri) -> Option<String> {
    let mut hosts = headers.get_all(HOST).iter();
    let authority = match (hosts.next(), hosts.next()) {
        (Some(host), None) => Authority::try_from(host.as_bytes()).ok()?,
        (None, _) => uri.authority()?.clone(),
        (Some(_), Some(_)) => return None,
    };

    Some(bare(authority.host()))
}

/// `host` as it is compared: in lower case, an IPv6 address without its brackets, a name without the dot that may
/// end it.
fn bare(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

/// Whether `trusted`, a name or `*.` and a name for its subdomains, covers `host`.
fn covers(trusted: &str, host: &str) -> bool {
    match trusted.strip_prefix("*.") {
        Some(parent) => host
            .strip_suffix(parent)
            .is_some_and(|subdomain| subdomain.len() > 1 && subdomain.ends_with('.')),
        None => host == trusted,
    }
}

#[cfg(test)]
mod tests {
    use laravel::axum::http::{HeaderMap, HeaderValue, Uri};

    use super::TrustedHosts;

    const APP_URL: &str = "https://app.example";

    fn host(values: &[&[u8]]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append("host", HeaderValue::from_bytes(value).expect("a valid header value"));
        }
        headers
    }

    fn admitted(hosts: &TrustedHosts, headers: &HeaderMap) -> bool {
        hosts.admit(headers, &Uri::from_static("/mcp"), APP_URL)
    }

    #[test]
    fn the_applications_own_host_and_the_loopback_ones_are_admitted_on_any_port() {
        let none = TrustedHosts::default();

        for admitted_host in [
            &b"app.example"[..],
            b"APP.Example:443",
            b"app.example.",
            b"localhost:8000",
            b"127.0.0.1",
            b"[::1]:3000",
        ] {
            assert!(admitted(&none, &host(&[admitted_host])), "{admitted_host:?}");
        }
    }

    #[test]
    fn another_host_or_one_sent_twice_or_unreadable_is_refused() {
        let none = TrustedHosts::default();

        for refused in [
            host(&[b"elsewhere.example"]),
            host(&[b"app.example.elsewhere.example"]),
            host(&[b"sub.app.example"]),
            host(&[b"127.0.0.2"]),
            host(&[b"app.example", b"app.example"]),
            host(&[b"app.example", b"elsewhere.example"]),
            host(&[b"app.example\xff"]),
            host(&[b"app example"]),
            host(&[b""]),
            HeaderMap::new(),
        ] {
            assert!(!admitted(&none, &refused), "{refused:?}");
        }
    }

    #[test]
    fn without_a_host_header_the_authority_counts_as_http2_sends_it() {
        let none = TrustedHosts::default();

        assert!(none.admit(&HeaderMap::new(), &Uri::from_static("https://app.example/mcp"), APP_URL));
        assert!(!none.admit(
            &HeaderMap::new(),
            &Uri::from_static("https://elsewhere.example/mcp"),
            APP_URL
        ));
        assert!(!none.admit(
            &host(&[b"elsewhere.example"]),
            &Uri::from_static("https://app.example/mcp"),
            APP_URL
        ));
    }

    #[test]
    fn trusted_hosts_are_names_or_every_subdomain_of_one() {
        let trusted = TrustedHosts::new(["MCP.example.org", "*.tenants.example"]);

        for admitted_host in [
            &b"mcp.example.org"[..],
            b"a.tenants.example",
            b"a.b.tenants.example:8443",
        ] {
            assert!(admitted(&trusted, &host(&[admitted_host])), "{admitted_host:?}");
        }
        for refused in [
            &b"example.org"[..],
            b"tenants.example",
            b"eviltenants.example",
            b".tenants.example",
        ] {
            assert!(!admitted(&trusted, &host(&[refused])), "{refused:?}");
        }
    }
}
