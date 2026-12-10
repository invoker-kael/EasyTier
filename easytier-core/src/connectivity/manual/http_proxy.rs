//! Explicit per-peer HTTP CONNECT support for ordinary authorized forward proxies.
//! Reuse the host socket factory so Android VPN socket protection is retained.
//! Never accept proxy credentials in a peer URI, which is visible in diagnostics.

use std::collections::BTreeMap;

use anyhow::{Context, ensure};
use crate::config::upstream_proxy::{UpstreamProxyConfig, valid_profile_name, validate_headers};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use url::Url;

const MAX_RESPONSE_HEADER: usize = 16 * 1024;

pub(super) fn proxy_for_peer(peer: &Url) -> anyhow::Result<Option<Url>> {
    let mut proxy = None;
    for (key, value) in peer.query_pairs() {
        if key != "http_proxy" {
            continue;
        }
        ensure!(proxy.is_none(), "duplicate HTTP proxy setting");
        ensure!(peer.scheme() == "tcp", "HTTP proxy requires a TCP peer");
        let parsed = Url::parse(&value).context("invalid HTTP proxy URL")?;
        ensure!(
            parsed.scheme() == "http"
                && parsed.host().is_some()
                && parsed.port_or_known_default().is_some_and(|port| port != 0)
                && parsed.username().is_empty()
                && parsed.password().is_none()
                && parsed.query().is_none()
                && parsed.fragment().is_none()
                && parsed.path() == "/",
            "HTTP proxy must be an http://host:port URL without credentials or path"
        );
        proxy = Some(parsed);
    }
    if proxy.is_some() {
        authority(peer)?;
    }
    Ok(proxy)
}

pub(super) struct ResolvedProxy {
    pub url: Url,
    pub headers: BTreeMap<String, String>,
}

fn profile_name(peer: &Url) -> anyhow::Result<Option<String>> {
    let mut name = None;
    for (key, value) in peer.query_pairs() {
        if key != "upstream_proxy" {
            continue;
        }
        ensure!(name.is_none(), "duplicate upstream proxy reference");
        ensure!(peer.scheme() == "tcp", "upstream proxy requires a TCP peer");
        ensure!(valid_profile_name(&value), "invalid upstream proxy profile name");
        name = Some(value.into_owned());
    }
    if name.is_some() {
        authority(peer)?;
    }
    Ok(name)
}

pub(super) fn has_proxy(peer: &Url) -> anyhow::Result<bool> {
    let legacy = proxy_for_peer(peer)?;
    let name = profile_name(peer)?;
    ensure!(legacy.is_none() || name.is_none(), "multiple proxy settings for peer");
    Ok(legacy.is_some() || name.is_some())
}

pub(super) fn resolve_proxy(
    peer: &Url,
    profiles: &[UpstreamProxyConfig],
) -> anyhow::Result<Option<ResolvedProxy>> {
    has_proxy(peer)?;
    if let Some(name) = profile_name(peer)? {
        let profile = profiles.iter().find(|profile| profile.name == name)
            .context("referenced upstream proxy profile does not exist")?;
        return Ok(Some(ResolvedProxy { url: profile.url()?, headers: profile.headers.clone() }));
    }
    Ok(proxy_for_peer(peer)?.map(|url| ResolvedProxy { url, headers: BTreeMap::new() }))
}

fn authority(peer: &Url) -> anyhow::Result<String> {
    let host = peer.host_str().context("TCP peer has no host")?;
    let port = peer.port().unwrap_or(11010);
    ensure!(
        !host.is_empty()
            && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b))
            && port != 0,
        "invalid HTTP CONNECT destination"
    );
    Ok(format!("{host}:{port}"))
}

/// Reads exactly the header, never consuming bytes from the EasyTier tunnel.
pub(super) async fn negotiate<S>(
    socket: &mut S, peer: &Url, headers: &BTreeMap<String, String>,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let authority = authority(peer)?;
    validate_headers(headers)?;
    let host = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.as_str())
        .unwrap_or(&authority);
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {host}\r\n");
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("host") {
            continue;
        }
        request.push_str(name);
        request.push_str(": ");
        request.push_str(value);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    socket.write_all(request.as_bytes()).await?;
    socket.flush().await?;
    let mut response = Vec::new();
    while response.len() < MAX_RESPONSE_HEADER {
        response.push(socket.read_u8().await.context("HTTP proxy closed connection")?);
        if response.ends_with(b"\r\n\r\n") {
            let status_end = response
                .windows(2)
                .position(|pair| pair == b"\r\n")
                .context("missing HTTP proxy status line")?;
            let status = std::str::from_utf8(&response[..status_end])
                .context("invalid HTTP proxy status line")?;
            let mut fields = status.split_ascii_whitespace();
            ensure!(
                matches!(fields.next(), Some("HTTP/1.0" | "HTTP/1.1")),
                "invalid HTTP proxy response version"
            );
            let code = fields.next().context("missing HTTP proxy status code")?;
            ensure!(
                code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()),
                "invalid HTTP proxy status code"
            );
            let code: u16 = code.parse()?;
            ensure!(
                (200..300).contains(&code),
                "HTTP CONNECT rejected with status {code}"
            );
            return Ok(());
        }
    }
    anyhow::bail!("HTTP proxy response header exceeds limit")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_explicit_proxy() {
        let peer = Url::parse(
            "tcp://home.example:11010?http_proxy=http%3A%2F%2Fproxy.example%3A8080",
        )
        .unwrap();
        assert_eq!(
            proxy_for_peer(&peer).unwrap().unwrap().as_str(),
            "http://proxy.example:8080/"
        );
        assert_eq!(authority(&peer).unwrap(), "home.example:11010");
        let direct = Url::parse("tcp://home.example:11010").unwrap();
        assert!(proxy_for_peer(&direct).unwrap().is_none());
        let ipv6 = Url::parse("tcp://[2001:db8::1]:443").unwrap();
        assert_eq!(authority(&ipv6).unwrap(), "[2001:db8::1]:443");
        for invalid in [
            "udp://host:11010?http_proxy=http%3A%2F%2Fproxy.example",
            "tcp://host:11010?http_proxy=https%3A%2F%2Fproxy.example",
            "tcp://host:11010?http_proxy=http%3A%2F%2Fuser%3Apw%40proxy.example",
            "tcp://host:11010?http_proxy=http%3A%2F%2Fproxy.example%2Ffoo",
            "tcp://host:11010?http_proxy=http%3A%2F%2Fproxy.example&http_proxy=http%3A%2F%2Fother.example",
        ] {
            assert!(proxy_for_peer(&Url::parse(invalid).unwrap()).is_err());
        }
    }

    #[test]
    fn named_profile_validates_and_rejects_ambiguous_headers() {
        let peer = Url::parse("tcp://home.example:11010?upstream_proxy=test").unwrap();
        let profile = UpstreamProxyConfig {
            name: "test".to_owned(),
            server: "proxy.example".to_owned(),
            port: 8080,
            headers: BTreeMap::from([("X-Test".to_owned(), "example".to_owned())]),
        };
        let resolved = resolve_proxy(&peer, &[profile]).unwrap().unwrap();
        assert_eq!(resolved.url.as_str(), "http://proxy.example:8080/");
        assert_eq!(resolved.headers.get("X-Test").unwrap(), "example");
        assert!(resolve_proxy(&peer, &[]).is_err());
        assert!(validate_headers(&BTreeMap::from([("Host".to_owned(), "proxy.example".to_owned())])).is_ok());
        for invalid in ["", "host:0", "host:65536", "host:", "user@host", "host/path", "host name", "host\r\nX-Test: yes"] {
            assert!(validate_headers(&BTreeMap::from([("Host".to_owned(), invalid.to_owned())])).is_err());
        }
        assert!(validate_headers(&BTreeMap::from([
            ("Host".to_owned(), "proxy.example".to_owned()),
            ("hOsT".to_owned(), "other.example".to_owned()),
        ])).is_err());
        assert!(validate_headers(&BTreeMap::from([("Content-Length".to_owned(), "1".to_owned())])).is_err());
        assert!(validate_headers(&BTreeMap::from([("X-Test".to_owned(), "x\r\nInjected: yes".to_owned())])).is_err());
    }

    #[tokio::test]
    async fn preserves_tunnel_payload_after_connect() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let peer = Url::parse("tcp://home.example:11010").unwrap();
        let task = tokio::spawn(async move {
            let expected = b"CONNECT home.example:11010 HTTP/1.1\r\nHost: home.example:11010\r\n\r\n";
            let mut request = vec![0; expected.len()];
            server.read_exact(&mut request).await.unwrap();
            assert_eq!(request.as_slice(), expected);
            server
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\npayload")
                .await
                .unwrap();
        });
        negotiate(&mut client, &peer, &BTreeMap::new()).await.unwrap();
        let mut payload = [0; 7];
        client.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"payload");
        task.await.unwrap();
    }

    #[tokio::test]
    async fn upstream_proxy_headers_are_sent_only_during_connect() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let peer = Url::parse("tcp://home.example:11010").unwrap();
        let headers = BTreeMap::from([("X-Example".to_owned(), "fixture-value".to_owned())]);
        let task = tokio::spawn(async move {
            let expected = b"CONNECT home.example:11010 HTTP/1.1\r\nHost: home.example:11010\r\nX-Example: fixture-value\r\n\r\n";
            let mut request = vec![0; expected.len()];
            server.read_exact(&mut request).await.unwrap();
            assert_eq!(request.as_slice(), expected);
            server.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
            let mut payload = [0; 7];
            server.read_exact(&mut payload).await.unwrap();
            assert_eq!(&payload, b"payload");
        });
        negotiate(&mut client, &peer, &headers).await.unwrap();
        client.write_all(b"payload").await.unwrap();
        task.await.unwrap();
    }

    #[tokio::test]
    async fn explicit_host_is_sent_once_without_changing_connect_target() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let peer = Url::parse("tcp://home.example:11010").unwrap();
        let headers = BTreeMap::from([
            ("hOsT".to_owned(), "proxy.example:8080".to_owned()),
            ("X-Example".to_owned(), "fixture-value".to_owned()),
        ]);
        let task = tokio::spawn(async move {
            let expected = b"CONNECT home.example:11010 HTTP/1.1\r\nHost: proxy.example:8080\r\nX-Example: fixture-value\r\n\r\n";
            let mut request = vec![0; expected.len()];
            server.read_exact(&mut request).await.unwrap();
            assert_eq!(request.as_slice(), expected);
            server.write_all(b"HTTP/1.1 200 OK\r\n\r\npayload").await.unwrap();
        });
        negotiate(&mut client, &peer, &headers).await.unwrap();
        let mut payload = [0; 7];
        client.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"payload");
        task.await.unwrap();
    }

    #[tokio::test]
    async fn rejects_non_success_and_oversized_response() {
        for response in [
            b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n".to_vec(),
            vec![b'x'; MAX_RESPONSE_HEADER],
        ] {
            let (mut client, mut server) = tokio::io::duplex(MAX_RESPONSE_HEADER + 1024);
            server.write_all(&response).await.unwrap();
            let peer = Url::parse("tcp://home.example:11010").unwrap();
            assert!(negotiate(&mut client, &peer, &BTreeMap::new()).await.is_err());
        }
    }
}
