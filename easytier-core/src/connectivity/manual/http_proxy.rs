//! Explicit per-peer HTTP CONNECT support for ordinary authorized forward proxies.
//! Reuse the host socket factory so Android VPN socket protection is retained.
//! Never accept proxy credentials in a peer URI, which is visible in diagnostics.

use std::collections::BTreeMap;

use crate::config::upstream_proxy::{UpstreamProxyConfig, valid_profile_name, validate_headers};
use anyhow::{Context, ensure};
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
    pub profile: Option<UpstreamProxyConfig>,
}
impl ResolvedProxy {
    pub(super) fn kind(&self) -> &str {
        self.profile
            .as_ref()
            .map(UpstreamProxyConfig::kind)
            .unwrap_or("http")
    }
    pub(super) fn prefix(&self) -> &'static str {
        match self.kind() {
            "https" => "https-connect",
            "socks5" => "socks5",
            "socks4" => "socks4",
            "socks4a" => "socks4a",
            _ => "http-connect",
        }
    }
}

fn profile_name(peer: &Url) -> anyhow::Result<Option<String>> {
    let mut name = None;
    for (key, value) in peer.query_pairs() {
        if key != "upstream_proxy" {
            continue;
        }
        ensure!(name.is_none(), "duplicate upstream proxy reference");
        ensure!(peer.scheme() == "tcp", "upstream proxy requires a TCP peer");
        ensure!(
            valid_profile_name(&value),
            "invalid upstream proxy profile name"
        );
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
    ensure!(
        legacy.is_none() || name.is_none(),
        "multiple proxy settings for peer"
    );
    Ok(legacy.is_some() || name.is_some())
}

pub(super) fn resolve_proxy(
    peer: &Url,
    profiles: &[UpstreamProxyConfig],
) -> anyhow::Result<Option<ResolvedProxy>> {
    has_proxy(peer)?;
    if let Some(name) = profile_name(peer)? {
        let profile = profiles
            .iter()
            .find(|profile| profile.name == name)
            .context("referenced upstream proxy profile does not exist")?;
        return Ok(Some(ResolvedProxy {
            url: profile.url()?,
            headers: profile.headers.clone(),
            profile: Some(profile.clone()),
        }));
    }
    Ok(proxy_for_peer(peer)?.map(|url| ResolvedProxy {
        url,
        headers: BTreeMap::new(),
        profile: None,
    }))
}

fn authority(peer: &Url) -> anyhow::Result<String> {
    let host = peer.host_str().context("TCP peer has no host")?;
    let port = peer.port().unwrap_or(11010);
    ensure!(
        !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b))
            && port != 0,
        "invalid HTTP CONNECT destination"
    );
    Ok(format!("{host}:{port}"))
}

/// Reads exactly the header, never consuming bytes from the EasyTier tunnel.
pub(super) async fn negotiate<S>(
    socket: &mut S,
    peer: &Url,
    headers: &BTreeMap<String, String>,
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
        response.push(
            socket
                .read_u8()
                .await
                .context("HTTP proxy closed connection")?,
        );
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

// SOCKS negotiation reads only its own response; the subsequent stream is the EasyTier tunnel.
async fn socks5<S: AsyncRead + AsyncWrite + Unpin>(
    socket: &mut S,
    peer: &Url,
    user: Option<(&str, &str)>,
) -> anyhow::Result<()> {
    let method = if user.is_some() { 2 } else { 0 };
    socket.write_all(&[5, 1, method]).await?;
    socket.flush().await?;
    let mut reply = [0; 2];
    socket.read_exact(&mut reply).await?;
    ensure!(
        reply == [5, method],
        "SOCKS5 authentication method rejected"
    );
    if let Some((username, password)) = user {
        let mut auth = vec![1, username.len() as u8];
        auth.extend_from_slice(username.as_bytes());
        auth.push(password.len() as u8);
        auth.extend_from_slice(password.as_bytes());
        socket.write_all(&auth).await?;
        socket.flush().await?;
        socket.read_exact(&mut reply).await?;
        ensure!(reply == [1, 0], "SOCKS5 authentication failed");
    }
    let host = peer
        .host_str()
        .context("missing SOCKS5 target")?
        .trim_matches(['[', ']']);
    let mut request = vec![5, 1, 0];
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            request.push(1);
            request.extend_from_slice(&ip.octets());
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            request.push(4);
            request.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            ensure!(
                !host.is_empty() && host.len() <= 255,
                "invalid SOCKS5 target domain"
            );
            request.extend_from_slice(&[3, host.len() as u8]);
            request.extend_from_slice(host.as_bytes());
        }
    }
    request.extend_from_slice(&peer.port().unwrap_or(11010).to_be_bytes());
    socket.write_all(&request).await?;
    socket.flush().await?;
    let mut result = [0; 4];
    socket.read_exact(&mut result).await?;
    ensure!(result[0] == 5 && result[2] == 0, "invalid SOCKS5 response");
    ensure!(
        result[1] == 0,
        "SOCKS5 CONNECT rejected with status {}",
        result[1]
    );
    let len = match result[3] {
        1 => 4,
        4 => 16,
        3 => socket.read_u8().await? as usize,
        _ => anyhow::bail!("invalid SOCKS5 response address type"),
    };
    let mut bound = vec![0; len + 2];
    socket.read_exact(&mut bound).await?;
    Ok(())
}

async fn socks4<S: AsyncRead + AsyncWrite + Unpin>(
    socket: &mut S,
    port: u16,
    ip: std::net::Ipv4Addr,
    domain: Option<&str>,
    user_id: &str,
) -> anyhow::Result<()> {
    let mut request = vec![4, 1];
    request.extend_from_slice(&port.to_be_bytes());
    request.extend_from_slice(&ip.octets());
    request.extend_from_slice(user_id.as_bytes());
    request.push(0);
    if let Some(domain) = domain {
        ensure!(
            !domain.is_empty() && domain.len() <= 253 && !domain.as_bytes().contains(&0),
            "invalid SOCKS4a domain"
        );
        request.extend_from_slice(domain.as_bytes());
        request.push(0);
    }
    socket.write_all(&request).await?;
    socket.flush().await?;
    let mut reply = [0; 8];
    socket.read_exact(&mut reply).await?;
    ensure!(
        reply[0] == 0 && reply[1] == 90,
        "SOCKS4 CONNECT rejected with status {}",
        reply[1]
    );
    Ok(())
}

pub(super) async fn upgrade_proxy<S: crate::socket::tcp::VirtualTcpSocket>(
    mut socket: S,
    peer: Url,
    proxy: &ResolvedProxy,
    dns: &dyn crate::host::dns::DnsResolver,
    context: crate::socket::SocketContext,
    protocol: &dyn crate::connectivity::protocol::ClientProtocolUpgrader<S>,
) -> anyhow::Result<Box<dyn crate::tunnel::Tunnel>> {
    use crate::connectivity::transport::ConnectedTransport;
    use base64::Engine as _;
    let user = proxy
        .profile
        .as_ref()
        .and_then(|p| p.username.as_deref().zip(p.password.as_deref()));
    match proxy.kind() {
        "http" | "https" => {
            let mut headers = proxy.headers.clone();
            if let Some((username, password)) = user {
                let basic = base64::engine::general_purpose::STANDARD
                    .encode(format!("{username}:{password}"));
                headers.insert("Proxy-Authorization".to_owned(), format!("Basic {basic}"));
            }
            if proxy.kind() == "https" {
                #[cfg(feature = "endpoint-discovery")]
                {
                    let profile = proxy.profile.as_ref().context("missing HTTPS profile")?;
                    let mut tls = tls_proxy::connect(socket, &proxy.url, profile).await?;
                    negotiate(&mut tls, &peer, &headers).await?;
                    return Ok(crate::connectivity::protocol::raw::upgrade_connected_tcp(
                        tls, peer,
                    )?);
                }
                #[cfg(not(feature = "endpoint-discovery"))]
                anyhow::bail!("HTTPS proxy support is disabled in this build");
            }
            negotiate(&mut socket, &peer, &headers).await?;
        }
        "socks5" => socks5(&mut socket, &peer, user).await?,
        "socks4" | "socks4a" => {
            let host = peer
                .host_str()
                .context("missing SOCKS4 target")?
                .trim_matches(['[', ']']);
            let target = host.parse::<std::net::IpAddr>();
            let (ip, domain) = match target {
                Ok(std::net::IpAddr::V4(ip)) => (ip, None),
                Ok(std::net::IpAddr::V6(_)) => {
                    anyhow::bail!("SOCKS4 does not support IPv6 targets")
                }
                Err(_) if proxy.kind() == "socks4a" => {
                    (std::net::Ipv4Addr::new(0, 0, 0, 1), Some(host))
                }
                Err(_) => {
                    let addresses = super::resolve_url_addrs(
                        &peer,
                        11010,
                        context.with_ip_version(crate::socket::IpVersion::V4),
                        dns,
                    )
                    .await?;
                    let ip = addresses
                        .into_iter()
                        .find_map(|addr| match addr {
                            std::net::SocketAddr::V4(addr) => Some(*addr.ip()),
                            _ => None,
                        })
                        .context("SOCKS4 target has no IPv4 address")?;
                    (ip, None)
                }
            };
            let user_id = proxy
                .profile
                .as_ref()
                .and_then(|p| p.user_id.as_deref())
                .unwrap_or("");
            socks4(
                &mut socket,
                peer.port().unwrap_or(11010),
                ip,
                domain,
                user_id,
            )
            .await?;
        }
        _ => anyhow::bail!("unsupported upstream proxy protocol"),
    }
    protocol
        .upgrade_client(ConnectedTransport::Tcp(socket), peer)
        .await
}

#[cfg(feature = "endpoint-discovery")]
mod tls_proxy {
    use crate::{config::upstream_proxy::UpstreamProxyConfig, socket::tcp::VirtualTcpSocket};
    use anyhow::Context as _;
    use rustls::{
        ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        pki_types::{CertificateDer, ServerName, UnixTime},
    };
    use std::{
        io,
        net::SocketAddr,
        pin::Pin,
        sync::Arc,
        task::{Context, Poll},
    };
    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
    use tokio_rustls::{TlsConnector, client::TlsStream};

    // Explicit opt-in bypasses chain and hostname checks, but still validates
    // the handshake signature and retains encryption. Never used by default.
    #[derive(Debug)]
    struct InsecureVerifier(Arc<rustls::crypto::CryptoProvider>);
    impl ServerCertVerifier for InsecureVerifier {
        fn verify_server_cert(
            &self,
            _: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            rustls::crypto::verify_tls12_signature(
                message,
                cert,
                dss,
                &self.0.signature_verification_algorithms,
            )
        }
        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            rustls::crypto::verify_tls13_signature(
                message,
                cert,
                dss,
                &self.0.signature_verification_algorithms,
            )
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    pub(super) struct TlsSocket<S>(TlsStream<S>);
    impl<S: VirtualTcpSocket> AsyncRead for TlsSocket<S> {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Pin::new(&mut self.0).poll_read(cx, buf)
        }
    }
    impl<S: VirtualTcpSocket> AsyncWrite for TlsSocket<S> {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.0).poll_write(cx, buf)
        }
        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.0).poll_flush(cx)
        }
        fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.0).poll_shutdown(cx)
        }
    }
    impl<S: VirtualTcpSocket> VirtualTcpSocket for TlsSocket<S> {
        fn local_addr(&self) -> io::Result<SocketAddr> {
            self.0.get_ref().0.local_addr()
        }
        fn peer_addr(&self) -> io::Result<SocketAddr> {
            self.0.get_ref().0.peer_addr()
        }
    }
    pub(super) async fn connect<S: VirtualTcpSocket>(
        socket: S,
        url: &url::Url,
        profile: &UpstreamProxyConfig,
    ) -> anyhow::Result<TlsSocket<S>> {
        let host = profile
            .tls_server_name
            .as_deref()
            .or_else(|| url.host_str())
            .context("missing HTTPS proxy server name")?
            .trim_matches(['[', ']']);
        let name = ServerName::try_from(host.to_owned())
            .map_err(|_| anyhow::anyhow!("invalid HTTPS proxy server name"))?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()?;
        let config = if profile.allow_insecure.unwrap_or(false) {
            tracing::warn!(proxy = %profile.name, "HTTPS proxy certificate verification explicitly disabled");
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(InsecureVerifier(provider)))
                .with_no_client_auth()
        } else {
            #[cfg(feature = "system-certificates")]
            let builder = {
                use rustls_platform_verifier::BuilderVerifierExt as _;
                builder
                    .with_platform_verifier()
                    .context("loading platform TLS verifier failed")?
            };
            #[cfg(not(feature = "system-certificates"))]
            let builder = builder.with_root_certificates(rustls::RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            });
            builder.with_no_client_auth()
        };
        let stream = TlsConnector::from(Arc::new(config))
            .connect(name, socket)
            .await
            .context("HTTPS proxy TLS handshake failed")?;
        Ok(TlsSocket(stream))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use base64::Engine as _;
        use rustls::pki_types::PrivatePkcs8KeyDer;
        use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

        // Public, disposable P-256 test certificate/key; never used for real connections.
        const CERT: &str = "MIIBnjCCAUWgAwIBAgIUBqT0azbYRDGpl7GEeqZwb5WOyREwCgYIKoZIzj0EAwIwGDEWMBQGA1UEAwwNcHJveHkuZXhhbXBsZTAeFw0yNjEyMTAxMzQ4MjdaFw0zNjEyMDcxMzQ4MjdaMBgxFjAUBgNVBAMMDXByb3h5LmV4YW1wbGUwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAQ/pz61X3CFvo3wv50WJ1KjhuZ4vB2BpVqrZ30Ge5ZxAEvt7GA4UG5j7tAdogr6PgFD5+MwFgcFA5lOY6y+y9aRo20wazAdBgNVHQ4EFgQUXa8TZXoAa7KE1JgcCl7RU2Mi2XkwHwYDVR0jBBgwFoAUXa8TZXoAa7KE1JgcCl7RU2Mi2XkwDwYDVR0TAQH/BAUwAwEB/zAYBgNVHREEETAPgg1wcm94eS5leGFtcGxlMAoGCCqGSM49BAMCA0cAMEQCIA8plb3ZJHKk1dCm59lOTHdi2kXO0Lsj0OTnjNJV5nBKAiAEpqTYhsAghNnFFdt3eLuYK3HXZiF+lZWpccDm1b2qbQ==";
        const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgv1xT+zxybJEgaANfjiGj+81W1+y2jk95fZ/LBSwb39uhRANCAAQ/pz61X3CFvo3wv50WJ1KjhuZ4vB2BpVqrZ30Ge5ZxAEvt7GA4UG5j7tAdogr6PgFD5+MwFgcFA5lOY6y+y9aR";

        struct TestSocket(DuplexStream);
        impl AsyncRead for TestSocket {
            fn poll_read(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                buf: &mut ReadBuf<'_>,
            ) -> Poll<io::Result<()>> {
                Pin::new(&mut self.0).poll_read(cx, buf)
            }
        }
        impl AsyncWrite for TestSocket {
            fn poll_write(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                buf: &[u8],
            ) -> Poll<io::Result<usize>> {
                Pin::new(&mut self.0).poll_write(cx, buf)
            }
            fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
                Pin::new(&mut self.0).poll_flush(cx)
            }
            fn poll_shutdown(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
            ) -> Poll<io::Result<()>> {
                Pin::new(&mut self.0).poll_shutdown(cx)
            }
        }
        impl VirtualTcpSocket for TestSocket {
            fn local_addr(&self) -> io::Result<SocketAddr> {
                Ok("127.0.0.1:12345".parse().unwrap())
            }
            fn peer_addr(&self) -> io::Result<SocketAddr> {
                Ok("127.0.0.1:443".parse().unwrap())
            }
        }

        #[tokio::test]
        async fn self_signed_tls_is_rejected_by_default_and_allowed_only_by_opt_in() {
            let cert = CertificateDer::from(
                base64::engine::general_purpose::STANDARD
                    .decode(CERT)
                    .unwrap(),
            );
            let key = PrivatePkcs8KeyDer::from(
                base64::engine::general_purpose::STANDARD
                    .decode(KEY)
                    .unwrap(),
            );
            let config = rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .unwrap();
            for allow in [false, true] {
                let (client, server) = tokio::io::duplex(8192);
                let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config.clone()));
                let task = tokio::spawn(async move {
                    let stream = acceptor.accept(server).await;
                    if !allow {
                        return;
                    }
                    let mut stream = stream.unwrap();
                    let expected =
                        b"CONNECT home.example:11010 HTTP/1.1\r\nHost: home.example:11010\r\n\r\n";
                    let mut request = vec![0; expected.len()];
                    stream.read_exact(&mut request).await.unwrap();
                    assert_eq!(&request, expected);
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\n\r\npayload")
                        .await
                        .unwrap();
                    stream.flush().await.unwrap();
                });
                let profile = UpstreamProxyConfig {
                    name: "test".into(),
                    server: "proxy.example".into(),
                    port: 443,
                    r#type: Some("https".into()),
                    allow_insecure: allow.then_some(true),
                    ..Default::default()
                };
                let result = connect(TestSocket(client), &profile.url().unwrap(), &profile).await;
                if allow {
                    let mut stream = result.unwrap();
                    super::super::negotiate(
                        &mut stream,
                        &"tcp://home.example:11010".parse().unwrap(),
                        &Default::default(),
                    )
                    .await
                    .unwrap();
                    let mut data = [0; 7];
                    stream.read_exact(&mut data).await.unwrap();
                    assert_eq!(&data, b"payload");
                } else {
                    assert!(result.is_err());
                }
                task.await.unwrap();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_explicit_proxy() {
        let peer =
            Url::parse("tcp://home.example:11010?http_proxy=http%3A%2F%2Fproxy.example%3A8080")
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
            ..Default::default()
        };
        let resolved = resolve_proxy(&peer, &[profile]).unwrap().unwrap();
        assert_eq!(resolved.url.as_str(), "http://proxy.example:8080/");
        assert_eq!(resolved.headers.get("X-Test").unwrap(), "example");
        assert!(resolve_proxy(&peer, &[]).is_err());
        assert!(
            validate_headers(&BTreeMap::from([(
                "Host".to_owned(),
                "proxy.example".to_owned()
            )]))
            .is_ok()
        );
        for invalid in [
            "",
            "host:0",
            "host:65536",
            "host:",
            "user@host",
            "host/path",
            "host name",
            "host\r\nX-Test: yes",
        ] {
            assert!(
                validate_headers(&BTreeMap::from([("Host".to_owned(), invalid.to_owned())]))
                    .is_err()
            );
        }
        assert!(
            validate_headers(&BTreeMap::from([
                ("Host".to_owned(), "proxy.example".to_owned()),
                ("hOsT".to_owned(), "other.example".to_owned()),
            ]))
            .is_err()
        );
        assert!(
            validate_headers(&BTreeMap::from([(
                "Content-Length".to_owned(),
                "1".to_owned()
            )]))
            .is_err()
        );
        assert!(
            validate_headers(&BTreeMap::from([(
                "X-Test".to_owned(),
                "x\r\nInjected: yes".to_owned()
            )]))
            .is_err()
        );
    }

    #[tokio::test]
    async fn preserves_tunnel_payload_after_connect() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let peer = Url::parse("tcp://home.example:11010").unwrap();
        let task = tokio::spawn(async move {
            let expected =
                b"CONNECT home.example:11010 HTTP/1.1\r\nHost: home.example:11010\r\n\r\n";
            let mut request = vec![0; expected.len()];
            server.read_exact(&mut request).await.unwrap();
            assert_eq!(request.as_slice(), expected);
            server
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\npayload")
                .await
                .unwrap();
        });
        negotiate(&mut client, &peer, &BTreeMap::new())
            .await
            .unwrap();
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
            server
                .write_all(b"HTTP/1.1 200 OK\r\n\r\npayload")
                .await
                .unwrap();
        });
        negotiate(&mut client, &peer, &headers).await.unwrap();
        let mut payload = [0; 7];
        client.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"payload");
        task.await.unwrap();
    }

    #[tokio::test]
    async fn socks5_remote_dns_auth_and_payload() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let task = tokio::spawn(async move {
            let mut method = [0; 3];
            server.read_exact(&mut method).await.unwrap();
            assert_eq!(method, [5, 1, 2]);
            server.write_all(&[5, 2]).await.unwrap();
            let mut auth = [0; 9];
            server.read_exact(&mut auth).await.unwrap();
            assert_eq!(&auth, b"\x01\x03usr\x03pwd");
            server.write_all(&[1, 0]).await.unwrap();
            let expected = b"\x05\x01\x00\x03\x0chome.example\x2b\x02";
            let mut req = vec![0; expected.len()];
            server.read_exact(&mut req).await.unwrap();
            assert_eq!(&req, expected);
            server
                .write_all(b"\x05\x00\x00\x01\x7f\x00\x00\x01\x00\x00payload")
                .await
                .unwrap();
        });
        socks5(
            &mut client,
            &"tcp://home.example:11010".parse().unwrap(),
            Some(("usr", "pwd")),
        )
        .await
        .unwrap();
        let mut payload = [0; 7];
        client.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"payload");
        task.await.unwrap();
    }

    #[tokio::test]
    async fn socks5_refuses_auth_downgrade_and_rejected_connect() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        server.write_all(&[5, 0]).await.unwrap();
        assert!(
            socks5(
                &mut client,
                &"tcp://home.example:11010".parse().unwrap(),
                Some(("usr", "pwd"))
            )
            .await
            .is_err()
        );

        let (mut client, mut server) = tokio::io::duplex(1024);
        server.write_all(&[5, 0, 5, 5, 0, 1]).await.unwrap();
        assert!(
            socks5(&mut client, &"tcp://192.0.2.1:11010".parse().unwrap(), None)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn socks5_ipv6_target_and_ipv6_bound_address() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let task = tokio::spawn(async move {
            let mut method = [0; 3];
            server.read_exact(&mut method).await.unwrap();
            assert_eq!(method, [5, 1, 0]);
            server.write_all(&[5, 0]).await.unwrap();
            let mut req = [0; 22];
            server.read_exact(&mut req).await.unwrap();
            assert_eq!(&req[..4], &[5, 1, 0, 4]);
            assert_eq!(
                &req[4..20],
                &"2001:db8::1"
                    .parse::<std::net::Ipv6Addr>()
                    .unwrap()
                    .octets()
            );
            assert_eq!(&req[20..], &11010u16.to_be_bytes());
            let mut response = vec![5, 0, 0, 4];
            response.extend_from_slice(&[0; 18]);
            response.push(42);
            server.write_all(&response).await.unwrap();
        });
        socks5(
            &mut client,
            &"tcp://[2001:db8::1]:11010".parse().unwrap(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(client.read_u8().await.unwrap(), 42);
        task.await.unwrap();
    }

    #[tokio::test]
    async fn socks4_and_socks4a_preserve_payload() {
        for remote_dns in [false, true] {
            let (mut client, mut server) = tokio::io::duplex(1024);
            let ip = if remote_dns {
                std::net::Ipv4Addr::new(0, 0, 0, 1)
            } else {
                std::net::Ipv4Addr::new(192, 0, 2, 1)
            };
            let domain = remote_dns.then_some("home.example");
            let task = tokio::spawn(async move {
                let mut expected = vec![4, 1, 0x2b, 0x02];
                expected.extend_from_slice(&ip.octets());
                expected.extend_from_slice(b"fixture\0");
                if remote_dns {
                    expected.extend_from_slice(b"home.example\0");
                }
                let mut request = vec![0; expected.len()];
                server.read_exact(&mut request).await.unwrap();
                assert_eq!(request, expected);
                server
                    .write_all(b"\x00\x5a\x00\x00\x00\x00\x00\x00payload")
                    .await
                    .unwrap();
            });
            socks4(&mut client, 11010, ip, domain, "fixture")
                .await
                .unwrap();
            let mut payload = [0; 7];
            client.read_exact(&mut payload).await.unwrap();
            assert_eq!(&payload, b"payload");
            task.await.unwrap();
        }
    }

    #[test]
    fn proxy_config_is_fail_closed_and_legacy_http_is_default() {
        let mut profile = UpstreamProxyConfig {
            name: "test".into(),
            server: "proxy.example".into(),
            port: 1080,
            ..Default::default()
        };
        assert_eq!(profile.kind(), "http");
        assert!(profile.url().is_ok());
        profile.r#type = Some("socks5".into());
        profile.username = Some("fixture".into());
        assert!(profile.url().is_err());
        profile.password = Some("fixture-password".into());
        assert!(profile.url().is_ok());
        assert!(!format!("{profile:?}").contains("fixture-password"));
        profile
            .headers
            .insert("Host".into(), "proxy.example".into());
        assert!(profile.url().is_err());
        profile.headers.clear();
        profile.allow_insecure = Some(true);
        assert!(profile.url().is_err());
        profile.r#type = Some("unsupported".into());
        assert!(profile.url().is_err());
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
            assert!(
                negotiate(&mut client, &peer, &BTreeMap::new())
                    .await
                    .is_err()
            );
        }
    }
}
