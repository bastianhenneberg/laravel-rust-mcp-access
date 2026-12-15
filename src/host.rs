//! The hosts the endpoint answers for. A page on another site can point that site's name at the machine the endpoint
//! runs on (DNS rebinding); the browser then calls the endpoint as that site, with its own origin, and names that
//! site in `Host`. The endpoint refuses such a host in every environment, also where the framework's `TrustHosts`
//! checks none, as on a developer's machine.

use laravel::axum::http::header::{HOST, HeaderName};
use laravel::axum::http::uri::Authority;
use laravel::axum::http::{HeaderMap, Uri};

/// The hosts every request may name: the machine itself.
const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

const X_FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");

/// The hosts besides the application's own and the loopback ones that requests may name, as
/// [`trust_hosts`](crate::McpAccessServiceProvider::trust_hosts) sets them.
#[derive(Debug, Clone)]
pub(crate) enum TrustedHosts {
    /// These names, and `*.` and a name for its subdomains.
    Only(Vec<String>),
    /// Every host, for `*`.
    Any,
}

impl Default for TrustedHosts {
    fn default() -> Self {
        Self::Only(Vec::new())
    }
}

/// Why a request doesn't reach the endpoint, for the log.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// It names no host that can be read: none, one it can't parse, `Host` twice, one with user info, or an unreadable
    /// forwarded one.
    Unreadable,
    /// It names this host, which isn't the application's, a loopback one or a trusted one.
    Host(String),
}

impl TrustedHosts {
    /// `hosts` as the framework's `trust_hosts` takes them: `*` trusts every host, the case doesn't count, and a
    /// port, which the framework's list never matches, is left out here.
    pub(crate) fn new(hosts: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let hosts: Vec<String> = hosts.into_iter().map(Into::into).collect();
        if hosts.iter().any(|host| host == "*") {
            return Self::Any;
        }

        Self::Only(hosts.iter().map(|host| bare(without_port(host))).collect())
    }

    /// Whether a request with `headers` to `uri` names the host of `app_url`, a loopback one or a trusted one. The
    /// port doesn't count.
    pub(crate) fn admit(&self, headers: &HeaderMap, uri: &Uri, app_url: &str) -> Result<(), Refused> {
        let Some(named) = named_host(headers, uri) else {
            return Err(Refused::Unreadable);
        };
        let own = app_url.parse::<Uri>().ok().and_then(|url| url.host().map(bare));
        let admitted = match self {
            Self::Any => true,
            Self::Only(trusted) => {
                LOOPBACK.contains(&named.as_str())
                    || own.is_some_and(|own| own == named)
                    || trusted.iter().any(|trusted| covers(trusted, &named))
            }
        };

        if admitted { Ok(()) } else { Err(Refused::Host(named)) }
    }

    /// The issuer an authorization server in this application is for a request to `requested`, a URL of the
    /// application as the request named it, written as laravel-rust-oauth writes it, so that the resource here is
    /// the one it binds tokens to: `app_url` without a trailing slash, unless the request names another host trusted
    /// here. Then `app_url`'s scheme and that host, in lower case and without the dot that may end it, with the port
    /// the request named unless it is the scheme's own. The loopback hosts, which every request may name, are no
    /// issuer of their own, unless the list is `*`: under it, every host a request names is one.
    pub(crate) fn issuer(&self, app_url: &str, requested: &str) -> String {
        let own = app_url.trim_end_matches('/').to_owned();
        let (Ok(app), Ok(requested)) = (app_url.parse::<Uri>(), requested.parse::<Uri>()) else {
            return own;
        };
        let (Some(scheme), Some(host)) = (app.scheme_str(), requested.host().map(lower_without_dot)) else {
            return own;
        };
        let trusted = match self {
            Self::Any => true,
            Self::Only(trusted) => trusted.iter().any(|trusted| covers(trusted, &bare(&host))),
        };
        if app
            .host()
            .map(lower_without_dot)
            .is_none_or(|app_host| app_host == host)
            || !trusted
        {
            return own;
        }

        match requested.port_u16() {
            Some(port) if Some(port) != default_port(scheme) => format!("{scheme}://{host}:{port}"),
            _ => format!("{scheme}://{host}"),
        }
    }
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "https" => Some(443),
        "http" => Some(80),
        _ => None,
    }
}

/// `host` in lower case and without the one dot that may end it, an IPv6 address still in its brackets: as it is
/// written in an issuer.
fn lower_without_dot(host: &str) -> String {
    host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase()
}

/// The host a request names, without its port and in lower case, where the framework finds it too: the one a trusted
/// proxy forwards (the kernel removes the header from anyone else), else the `Host` header, else the authority, as
/// HTTP/2 sends it. A `Host` sent twice, or one with user info or no host in it, names none.
fn named_host(headers: &HeaderMap, uri: &Uri) -> Option<String> {
    let authority = if let Some(forwarded) = headers.get(X_FORWARDED_HOST) {
        let first = forwarded.to_str().ok()?.split(',').next()?.trim();
        Authority::try_from(first).ok()?
    } else {
        let mut hosts = headers.get_all(HOST).iter();
        match (hosts.next(), hosts.next()) {
            (Some(host), None) => Authority::try_from(host.as_bytes()).ok()?,
            (None, _) => uri.authority()?.clone(),
            (Some(_), Some(_)) => return None,
        }
    };
    if authority.as_str().contains('@') {
        return None;
    }

    Some(bare(authority.host()))
}

/// `host` as it is compared: in lower case, an IPv6 address without its brackets, a name without the one dot that
/// may end it.
fn bare(host: &str) -> String {
    let host = host.trim_start_matches('[').trim_end_matches(']');

    host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase()
}

/// `host` without the port after it, as in `mcp.example.com:8443` or `[::1]:8443`.
fn without_port(host: &str) -> &str {
    if host.starts_with('[') {
        let closing_bracket = host.find(']').map_or(host.len(), |at| at + 1);
        return &host[..closing_bracket];
    }
    match host.split_once(':') {
        Some((name, port)) if !port.contains(':') => name,
        _ => host,
    }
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

    use super::{Refused, TrustedHosts};

    const APP_URL: &str = "https://app.example";

    fn host(values: &[&[u8]]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append("host", HeaderValue::from_bytes(value).expect("a valid header value"));
        }
        headers
    }

    fn admitted(hosts: &TrustedHosts, headers: &HeaderMap) -> bool {
        hosts.admit(headers, &Uri::from_static("/mcp"), APP_URL).is_ok()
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
            host(&[b"elsewhere@app.example"]),
            host(&[b"app.example.."]),
            host(&[b""]),
            HeaderMap::new(),
        ] {
            assert!(!admitted(&none, &refused), "{refused:?}");
        }
    }

    #[test]
    fn without_a_host_header_the_authority_counts_as_http2_sends_it() {
        let none = TrustedHosts::default();

        let admitted = |headers: &HeaderMap, uri| none.admit(headers, &Uri::from_static(uri), APP_URL).is_ok();

        assert!(admitted(&HeaderMap::new(), "https://app.example/mcp"));
        assert!(!admitted(&HeaderMap::new(), "https://elsewhere.example/mcp"));
        assert!(!admitted(&HeaderMap::new(), "https://elsewhere@app.example/mcp"));
        assert!(!admitted(&host(&[b"elsewhere.example"]), "https://app.example/mcp"));
    }

    #[test]
    fn a_host_a_trusted_proxy_forwards_counts_instead_of_the_one_it_asked() {
        let none = TrustedHosts::default();
        let forwarded = |value: &'static str| {
            let mut headers = host(&[b"app-internal:8000"]);
            headers.insert("x-forwarded-host", HeaderValue::from_static(value));
            headers
        };

        assert!(admitted(&none, &forwarded("app.example")));
        assert!(admitted(&none, &forwarded("app.example:443, proxy.internal")));
        assert!(!admitted(&none, &forwarded("elsewhere.example")));
        assert!(!admitted(&none, &forwarded("")));
        assert!(!admitted(&none, &host(&[b"app-internal:8000"])));
    }

    #[test]
    fn a_refusal_names_the_host_it_refused() {
        let none = TrustedHosts::default();

        assert_eq!(
            none.admit(&host(&[b"Elsewhere.example:80"]), &Uri::from_static("/mcp"), APP_URL),
            Err(Refused::Host("elsewhere.example".to_owned()))
        );
        assert_eq!(
            none.admit(
                &host(&[b"app.example", b"app.example"]),
                &Uri::from_static("/mcp"),
                APP_URL
            ),
            Err(Refused::Unreadable)
        );
    }

    #[test]
    fn trusted_hosts_are_names_or_every_subdomain_of_one() {
        let trusted = TrustedHosts::new(["MCP.example.org:8443", "*.tenants.example", "[::2]:8443"]);

        for admitted_host in [
            &b"mcp.example.org"[..],
            b"a.tenants.example",
            b"a.b.tenants.example:8443",
            b"[::2]",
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

    #[test]
    fn an_issuer_is_app_urls_unless_a_request_names_a_host_trusted_here() {
        let tenants = TrustedHosts::new(["*.tenants.example", "Shop.Example:8443"]);
        let app_url = "https://app.example/";

        for (requested, issuer) in [
            ("https://a.tenants.example/", "https://a.tenants.example"),
            ("https://A.Tenants.Example./", "https://a.tenants.example"),
            ("http://a.tenants.example/", "https://a.tenants.example"),
            ("https://a.tenants.example:443/", "https://a.tenants.example"),
            ("https://a.tenants.example:8443/", "https://a.tenants.example:8443"),
            ("https://shop.example/", "https://shop.example"),
            ("https://app.example/", "https://app.example"),
            ("https://APP.example./", "https://app.example"),
            ("https://tenants.example/", "https://app.example"),
            ("https://eviltenants.example/", "https://app.example"),
            ("https://.tenants.example/", "https://app.example"),
            ("https://a.tenants.example.evil.example/", "https://app.example"),
            ("http://localhost:8000/", "https://app.example"),
            ("https://[::1]/", "https://app.example"),
        ] {
            assert_eq!(tenants.issuer(app_url, requested), issuer, "{requested}");
        }

        for requested in ["https://a.tenants.example/", "http://elsewhere.example:8080/"] {
            assert_eq!(
                TrustedHosts::default().issuer(app_url, requested),
                "https://app.example"
            );
        }
        assert_eq!(
            TrustedHosts::new(["*"]).issuer(app_url, "https://[::2]:8443/"),
            "https://[::2]:8443"
        );
        assert_eq!(
            TrustedHosts::new(["*"]).issuer(app_url, "https://app.example:8443/"),
            "https://app.example",
            "APP_URL's host on another port"
        );
        assert_eq!(
            TrustedHosts::new(["*"]).issuer("http://localhost:8000", "http://LOCALHOST:8000/"),
            "http://localhost:8000"
        );
    }

    #[test]
    fn a_star_trusts_every_host_as_in_the_framework() {
        let every = TrustedHosts::new(["mcp.example.org", "*"]);

        assert!(admitted(&every, &host(&[b"anything.example"])));
        assert!(!admitted(&every, &host(&[b"app.example", b"app.example"])));
    }
}
