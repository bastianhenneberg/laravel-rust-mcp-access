//! The hosts the endpoint answers for. A page on another site can point that site's name at the machine the endpoint
//! runs on (DNS rebinding); the browser then calls the endpoint as that site, with its own origin, and names that
//! site in `Host`. The endpoint refuses such a host in every environment, also where the framework's `TrustHosts`
//! checks none, as on a developer's machine.

use laravel::axum::http::header::{HOST, HeaderName};
use laravel::axum::http::uri::Authority;
use laravel::axum::http::{HeaderMap, Uri};
use laravel_rust_support::{TrustedHosts, bare_host};

/// The hosts every request may name: the machine itself.
const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

const X_FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");

/// Why a request doesn't reach the endpoint, for the log.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// It names no host that can be read: none, one it can't parse, `Host` twice, one with user info, or an unreadable
    /// forwarded one.
    Unreadable,
    /// It names this host, which isn't the application's, a loopback one or a trusted one.
    Host(String),
}

/// Whether a request with `headers` to `uri` names the host of `app_url`, a loopback one or one of `trusted`. The port
/// doesn't count.
pub(crate) fn admit(trusted: &TrustedHosts, headers: &HeaderMap, uri: &Uri, app_url: &str) -> Result<(), Refused> {
    let Some(named) = named_authority(headers, uri) else {
        return Err(Refused::Unreadable);
    };
    let host = bare_host(named.host());
    let own = app_url.parse::<Uri>().ok().and_then(|url| url.host().map(bare_host));
    // `trusts` takes the host as the request named it: it takes one dot off the end itself, and a second one stays.
    let is_admitted = LOOPBACK.contains(&host.as_str()) || own.as_ref() == Some(&host) || trusted.trusts(named.host());

    if is_admitted { Ok(()) } else { Err(Refused::Host(host)) }
}

/// The host a request names, with its port, where the framework finds it too: the one a trusted proxy forwards (the
/// kernel removes the header from anyone else), else the `Host` header, else the authority, as HTTP/2 sends it. A
/// `Host` sent twice, or one with user info or no host in it, names none.
fn named_authority(headers: &HeaderMap, uri: &Uri) -> Option<Authority> {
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

    (!authority.as_str().contains('@')).then_some(authority)
}

#[cfg(test)]
mod tests {
    use laravel::axum::http::{HeaderMap, HeaderValue, Uri};

    use laravel_rust_support::TrustedHosts;

    use super::{Refused, admit};

    const APP_URL: &str = "https://app.example";

    fn host(values: &[&[u8]]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append("host", HeaderValue::from_bytes(value).expect("a valid header value"));
        }
        headers
    }

    fn admitted(hosts: &TrustedHosts, headers: &HeaderMap) -> bool {
        admit(hosts, headers, &Uri::from_static("/mcp"), APP_URL).is_ok()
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

        let admitted = |headers: &HeaderMap, uri| admit(&none, headers, &Uri::from_static(uri), APP_URL).is_ok();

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
            admit(
                &none,
                &host(&[b"Elsewhere.example:80"]),
                &Uri::from_static("/mcp"),
                APP_URL
            ),
            Err(Refused::Host("elsewhere.example".to_owned()))
        );
        assert_eq!(
            admit(
                &none,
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
            b"mcp.example.org.",
            b"a.tenants.example.",
            b"[::2]",
        ] {
            assert!(admitted(&trusted, &host(&[admitted_host])), "{admitted_host:?}");
        }
        for refused in [
            &b"example.org"[..],
            b"tenants.example",
            b"eviltenants.example",
            b".tenants.example",
            b"mcp.example.org..",
            b"mcp.example.org..:8443",
            b"a.tenants.example..",
        ] {
            assert!(!admitted(&trusted, &host(&[refused])), "{refused:?}");
        }
    }

    #[test]
    fn a_star_trusts_every_host_as_in_the_framework() {
        let every = TrustedHosts::new(["mcp.example.org", "*"]);

        assert!(admitted(&every, &host(&[b"anything.example"])));
        assert!(!admitted(&every, &host(&[b"app.example", b"app.example"])));
    }
}
