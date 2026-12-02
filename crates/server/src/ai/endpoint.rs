//! The AI endpoint roots: where a provider is called, and what is safe to keep.
//!
//! An endpoint is stored as an administrator typed it, so the check runs twice:
//! when the setting is written and again when it is read, because a value
//! stored by an older build must not send the API key over plain http.

use url::{Host, Url};

use crate::error::{ApiError, ApiResult};

/// The endpoint root in `text`, normalized for storage; empty means the default.
pub fn stored(text: &str) -> ApiResult<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let url = parse(text)?;
    Ok(url.to_string().trim_end_matches('/').to_owned())
}

/// The endpoint root in `text`, ready for a call.
pub fn url(text: &str) -> ApiResult<Url> {
    parse(text)
}

fn parse(text: &str) -> ApiResult<Url> {
    let parsed = Url::parse(text).map_err(|_| {
        ApiError::bad_request("invalid_url", "the AI endpoint is not an http(s) URL")
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
        return Err(ApiError::bad_request(
            "invalid_url",
            "the AI endpoint is an http or https address with a host",
        ));
    }
    // The key travels in a header and the URL is stored and audited, so a
    // credential in the address would sit in the database in clear text.
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ApiError::bad_request(
            "invalid_url",
            "the AI endpoint must not carry a user name or password; the key field holds the key",
        ));
    }
    // Plain http would put the key on the wire in clear text. A provider on this
    // machine or its own network is the exception: loopback, a private or
    // carrier-grade address (Tailscale and other VPNs use 100.64.0.0/10), a link
    // local one, `localhost`, an `.local` or `.internal` name, or a bare service
    // name such as a compose service. The rules cannot prove that a name resolves
    // to a private address; they allow what a self-hosted deployment uses, and an
    // administrator who knows otherwise keeps https.
    if parsed.scheme() == "http" && !is_local(parsed.host().as_ref()) {
        return Err(ApiError::bad_request(
            "insecure_url",
            "the AI endpoint needs https; plain http is allowed only for localhost, a service or local name, or a private, carrier-grade, or link-local address",
        ));
    }
    Ok(parsed)
}

/// Whether `host` names this machine or a network of its own.
fn is_local(host: Option<&Host<&str>>) -> bool {
    match host {
        Some(Host::Domain(name)) => {
            let name = name.to_ascii_lowercase();
            let suffix = |tail: &str| name.len() > tail.len() && name.ends_with(tail);
            name == "localhost"
                || !name.contains('.')
                || [".local", ".internal", ".home.arpa", ".lan"]
                    .iter()
                    .any(|tail| suffix(tail))
        }
        Some(Host::Ipv4(address)) => {
            address.is_loopback()
                || address.is_private()
                || address.is_link_local()
                // 100.64.0.0/10, the shared address space Tailscale hands out.
                || (address.octets()[0] == 100 && (64..=127).contains(&address.octets()[1]))
        }
        Some(Host::Ipv6(address)) => {
            let first = address.segments()[0];
            address.is_loopback()
                // Unique local, fc00::/7.
                || (first & 0xfe00) == 0xfc00
                // Link local, fe80::/10.
                || (first & 0xffc0) == 0xfe80
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_public_endpoint_needs_https() {
        assert!(stored("https://api.anthropic.com").is_ok());
        assert!(stored("http://api.example.com").is_err());
    }

    #[test]
    fn a_local_endpoint_may_use_http() {
        for local in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:11434",
            "http://192.168.1.9:11434",
            "http://100.101.102.103:11434", // a tailnet address
            "http://169.254.1.2:11434",     // link local
            "http://[::1]:11434",
            "http://[fd7a:115c::1]:11434", // unique local
            "http://[fe80::1]:11434",      // link local
            "http://ollama:11434",
            "http://nas.local:11434",
            "http://gateway.internal:11434",
            "http://pi.home.arpa:11434",
            "http://nas.lan:11434",
        ] {
            assert!(stored(local).is_ok(), "{local}");
        }
    }

    #[test]
    fn an_endpoint_carrying_credentials_is_refused() {
        let refused = stored("https://user:secret@api.example.com");

        assert_eq!(
            refused.expect_err("refused").code(),
            "invalid_url",
            "the address itself is refused, not only its scheme"
        );
    }
}
