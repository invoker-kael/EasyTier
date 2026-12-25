//! Named, opt-in upstream proxy profiles. Keep header values out of peer URLs.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpstreamProxyConfig {
    pub name: String,
    pub server: String,
    pub port: u32,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "type")]
    pub r#type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_server_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_insecure: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

impl std::fmt::Debug for UpstreamProxyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpstreamProxyConfig")
            .field("name", &self.name)
            .field("server", &self.server)
            .field("port", &self.port)
            .field("type", &self.kind())
            .field("allow_insecure", &self.allow_insecure)
            .field("credentials", &"<redacted>")
            .field("headers", &"<redacted>")
            .finish()
    }
}

pub fn valid_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

impl UpstreamProxyConfig {
    pub fn kind(&self) -> &str {
        self.r#type.as_deref().unwrap_or("http")
    }

    fn validate_protocol(&self) -> anyhow::Result<()> {
        let kind = self.kind();
        ensure!(
            matches!(kind, "http" | "https" | "socks5" | "socks4" | "socks4a"),
            "unsupported upstream proxy protocol"
        );
        let http = matches!(kind, "http" | "https");
        let socks4 = matches!(kind, "socks4" | "socks4a");
        ensure!(
            http || self.headers.is_empty(),
            "custom headers require HTTP or HTTPS proxy"
        );
        ensure!(
            !socks4 || (self.username.is_none() && self.password.is_none()),
            "SOCKS4 uses user_id, not username/password"
        );
        ensure!(
            socks4 || self.user_id.is_none(),
            "user_id requires SOCKS4 or SOCKS4a"
        );
        ensure!(
            kind == "https"
                || (self.tls_server_name.is_none() && !self.allow_insecure.unwrap_or(false)),
            "TLS options require HTTPS proxy"
        );
        if let Some(name) = &self.tls_server_name {
            ensure!(
                !name.is_empty()
                    && name.len() <= 253
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b)),
                "invalid TLS server name"
            );
        }
        if let Some(id) = &self.user_id {
            ensure!(
                id.len() <= 255 && !id.as_bytes().contains(&0),
                "invalid SOCKS4 user ID"
            );
        }
        match (&self.username, &self.password) {
            (None, None) => (),
            (Some(user), Some(pass)) => {
                ensure!(
                    !user.is_empty() && !pass.is_empty() && user.len() <= 255 && pass.len() <= 255,
                    "invalid proxy authentication credentials"
                );
                if http {
                    ensure!(
                        !user.contains(':')
                            && !user.chars().any(char::is_control)
                            && !pass.chars().any(char::is_control),
                        "invalid HTTP Basic credentials"
                    );
                    ensure!(
                        !self
                            .headers
                            .keys()
                            .any(|key| key.eq_ignore_ascii_case("Proxy-Authorization")),
                        "duplicate proxy authentication configuration"
                    );
                }
            }
            _ => anyhow::bail!("proxy authentication requires both username and password"),
        }
        #[cfg(not(feature = "endpoint-discovery"))]
        ensure!(
            kind != "https",
            "HTTPS proxy support is disabled in this build"
        );
        Ok(())
    }

    pub fn url(&self) -> anyhow::Result<Url> {
        ensure!(
            valid_profile_name(&self.name),
            "invalid upstream proxy name"
        );
        ensure!(
            (1..=65535).contains(&self.port),
            "invalid upstream proxy port"
        );
        ensure!(
            !self.server.is_empty()
                && self
                    .server
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b)),
            "invalid upstream proxy server"
        );
        let url = Url::parse(&format!("http://{}:{}", self.server, self.port))
            .context("invalid upstream proxy endpoint")?;
        ensure!(
            url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none()
                && url.port_or_known_default() == Some(self.port as u16),
            "invalid upstream proxy endpoint"
        );
        self.validate_protocol()?;
        validate_headers(&self.headers)?;
        Ok(url)
    }
}

/// Validate a single Host authority without permitting header injection,
/// userinfo, paths, whitespace, or an invalid explicit port.
fn validate_host_header(value: &str) -> anyhow::Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 512
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b)),
        "invalid proxy Host header"
    );
    let url = Url::parse(&format!("http://{value}/"))
        .map_err(|_| anyhow::anyhow!("invalid proxy Host header"))?;
    ensure!(
        url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.port_or_known_default().is_some_and(|port| port != 0)
            && !value.ends_with(':'),
        "invalid proxy Host header"
    );
    Ok(())
}

/// CONNECT uses the configured peer as the authority-form request target.
/// An explicit Host header is optional for compatible authorized proxies.
pub fn validate_headers(headers: &BTreeMap<String, String>) -> anyhow::Result<()> {
    let mut names = BTreeSet::new();
    let mut total = 0usize;
    ensure!(headers.len() <= 32, "too many proxy headers");
    for (name, value) in headers {
        ensure!(
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&b)),
            "invalid proxy header name"
        );
        let lower = name.to_ascii_lowercase();
        ensure!(names.insert(lower.clone()), "duplicate proxy header name");
        ensure!(
            !matches!(
                lower.as_str(),
                "content-length"
                    | "transfer-encoding"
                    | "trailer"
                    | "upgrade"
                    | "expect"
                    | "connection"
            ),
            "reserved CONNECT framing header"
        );
        ensure!(
            value
                .bytes()
                .all(|b| b == b'\t' || (0x20..=0x7e).contains(&b)),
            "invalid proxy header value"
        );
        if lower == "host" {
            validate_host_header(value)?;
        }
        total += name.len() + value.len() + 4;
        ensure!(total <= 8192, "proxy headers exceed size limit");
    }
    Ok(())
}

pub fn validate_profiles(profiles: &[UpstreamProxyConfig]) -> anyhow::Result<()> {
    let mut names = BTreeSet::new();
    for profile in profiles {
        profile.url()?;
        ensure!(
            names.insert(&profile.name),
            "duplicate upstream proxy profile name"
        );
    }
    Ok(())
}
