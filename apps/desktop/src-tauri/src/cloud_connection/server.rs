//! The Cloud server address, reduced to the one base address a token may ever be sent to.

use thiserror::Error;
use url::Url;

/// A validated Cloud base address: `https://host[:port][/context/root]`, or `http://` for a
/// loopback host only.
///
/// One host may serve several deployments under different context roots (`/ora-alpha`,
/// `/ora-beta`), each with its own accounts and tokens, so the token issued by a server is bound
/// to the whole base address, path included. Every route is the base followed by a fixed path,
/// joined as strings: resolving `/x` against the base as a URL would drop the context root and
/// send the request, and the token, to whatever else runs at the host's root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CloudServer {
    origin: String,
    base: String,
}

/// Why an entered address cannot be a Cloud server.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub(crate) enum InvalidServer {
    #[error("the address is not a URL")]
    NotUrl,
    #[error("the address must use https (http only for this computer)")]
    Scheme,
    #[error("the address must not carry a user name or password")]
    Credentials,
    #[error("the address must not carry a query")]
    Query,
    #[error("the address must not carry a fragment")]
    Fragment,
}

impl CloudServer {
    /// Normalizes what the user typed or pasted. A bare host gets `https://`; the host is lowercased
    /// and the default port dropped by the URL standard; the path is kept as the context root, with
    /// only trailing `/` removed and its case untouched. Credentials, a query and a fragment are
    /// refused rather than dropped: they cannot be part of a base address, and dropping them
    /// silently would hide that the pasted text was a page link rather than the server's address.
    ///
    /// The OraConsole plugin applies the same rules, so both find the same secure-store entry.
    pub(crate) fn parse(input: &str) -> Result<Self, InvalidServer> {
        let trimmed = input.trim();
        let candidate = if trimmed.contains("://") {
            trimmed.to_owned()
        } else {
            format!("https://{trimmed}")
        };
        let url = Url::parse(&candidate).map_err(|_| InvalidServer::NotUrl)?;
        let Some(host) = url.host() else {
            return Err(InvalidServer::NotUrl);
        };
        if !url.username().is_empty() || url.password().is_some() {
            return Err(InvalidServer::Credentials);
        }
        // Plain http is only acceptable where nothing but this computer can read the traffic.
        let loopback = match host {
            url::Host::Domain(name) => name.eq_ignore_ascii_case("localhost"),
            url::Host::Ipv4(address) => address.is_loopback(),
            url::Host::Ipv6(address) => address.is_loopback(),
        };
        match url.scheme() {
            "https" => {}
            "http" if loopback => {}
            _ => return Err(InvalidServer::Scheme),
        }
        // `Url` reports an empty `?` or `#` as `Some("")`, so a bare separator is refused too.
        if url.query().is_some() {
            return Err(InvalidServer::Query);
        }
        if url.fragment().is_some() {
            return Err(InvalidServer::Fragment);
        }
        let origin = url.origin().ascii_serialization();
        let base = format!("{origin}{}", url.path().trim_end_matches('/'));
        Ok(Self { origin, base })
    }

    /// The scheme, host and port alone, e.g. `https://cloud.example`; for decisions that are
    /// about the host, such as whether a proxy applies.
    pub(crate) fn origin(&self) -> &str {
        &self.origin
    }

    /// The base address exactly as stored, shown and used as the secure-store key, e.g.
    /// `https://cloud.example/ora-alpha`.
    pub(crate) fn base(&self) -> &str {
        &self.base
    }

    /// An absolute URL under the base address; `path` is a fixed route of the server contract and
    /// starts with `/`.
    pub(crate) fn endpoint(&self, path: &'static str) -> String {
        format!("{}{path}", self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::{CloudServer, InvalidServer};
    use pretty_assertions::assert_eq;

    /// Spellings of one server collapse to a single base address; the path is the context root.
    #[test]
    fn normalizes_to_one_base_address() {
        for (input, origin, base) in [
            (
                "cloud.example",
                "https://cloud.example",
                "https://cloud.example",
            ),
            (
                " HTTPS://Cloud.Example:443/ ",
                "https://cloud.example",
                "https://cloud.example",
            ),
            (
                "https://cloud.example:8443",
                "https://cloud.example:8443",
                "https://cloud.example:8443",
            ),
            (
                "http://127.0.0.1:8194",
                "http://127.0.0.1:8194",
                "http://127.0.0.1:8194",
            ),
            (
                "http://[::1]:8194/",
                "http://[::1]:8194",
                "http://[::1]:8194",
            ),
            (
                "http://localhost:5173",
                "http://localhost:5173",
                "http://localhost:5173",
            ),
            (
                "https://Cloud.Example/ora-alpha",
                "https://cloud.example",
                "https://cloud.example/ora-alpha",
            ),
            (
                "https://cloud.example:443/ora-beta//",
                "https://cloud.example",
                "https://cloud.example/ora-beta",
            ),
            (
                "cloud.example/teams/ora",
                "https://cloud.example",
                "https://cloud.example/teams/ora",
            ),
            (
                "http://127.0.0.1:8080/ora-alpha/",
                "http://127.0.0.1:8080",
                "http://127.0.0.1:8080/ora-alpha",
            ),
            // The path keeps its case: the server only answers on the exact spelling, so a
            // mistyped root fails loudly instead of being silently rewritten.
            (
                "https://cloud.example/Ora",
                "https://cloud.example",
                "https://cloud.example/Ora",
            ),
        ] {
            assert_eq!(
                CloudServer::parse(input)
                    .map(|server| (server.origin().to_owned(), server.base().to_owned())),
                Ok((origin.to_owned(), base.to_owned())),
                "{input}"
            );
        }
    }

    /// Routes are appended to the whole base address, so the context root is never lost.
    #[test]
    fn endpoints_keep_the_context_root() {
        let rooted = CloudServer::parse("https://cloud.example/ora-alpha/").expect("rooted");
        let bare = CloudServer::parse("https://cloud.example").expect("bare");
        assert_eq!(
            (
                rooted.endpoint("/api/v1/server"),
                rooted.endpoint("/desktop/authorize"),
                bare.endpoint("/api/v1/me"),
            ),
            (
                "https://cloud.example/ora-alpha/api/v1/server".to_owned(),
                "https://cloud.example/ora-alpha/desktop/authorize".to_owned(),
                "https://cloud.example/api/v1/me".to_owned(),
            )
        );
    }

    /// Anything that could carry the token over an open network, credentials, or a part that
    /// cannot belong to a base address is refused.
    #[test]
    fn refuses_unsafe_addresses() {
        for (input, error) in [
            ("", InvalidServer::NotUrl),
            ("http://cloud.example", InvalidServer::Scheme),
            ("ftp://cloud.example", InvalidServer::Scheme),
            (
                "https://user:pass@cloud.example",
                InvalidServer::Credentials,
            ),
            (
                "https://user@cloud.example/chat",
                InvalidServer::Credentials,
            ),
            ("http://cloud.example/chat", InvalidServer::Scheme),
            ("https://cloud.example/ora?x=1", InvalidServer::Query),
            ("https://cloud.example/ora?", InvalidServer::Query),
            ("https://cloud.example/ora#top", InvalidServer::Fragment),
            ("https://cloud.example/#", InvalidServer::Fragment),
        ] {
            assert_eq!(CloudServer::parse(input), Err(error), "{input}");
        }
    }
}
