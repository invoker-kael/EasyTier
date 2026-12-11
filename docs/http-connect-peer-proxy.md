# Experimental HTTP CONNECT upstream profiles

Configure an authorized HTTP forward proxy under Initial nodes, create a named profile, then select it on a TCP peer. The same shared form is used by Web and Tauri (including Android). The receiver continues to use the normal EasyTier TCP listener.

## TOML

```toml
[[upstream_proxy]]
name = "relay-1"
server = "proxy.example.com"
port = 8080

[upstream_proxy.headers]
X-Example = "example-value"

[[peer]]
uri = "tcp://home.example.com:11010?upstream_proxy=relay-1"
```

One profile can be reused for multiple TCP peers. The URI carries only a profile name, not header values. Existing `?http_proxy=http%3A%2F%2Fproxy.example.com%3A8080` URLs remain supported, without custom headers.

The prototype uses plain HTTP CONNECT. Host defaults to the target authority. An explicit Host header is permitted for authorized proxy compatibility; the CONNECT request target remains the configured TCP peer. Duplicate Host and HTTP framing headers are rejected. Header values are masked in the form and redacted in Debug and redacted TOML output, but normal config and management API storage contain the actual values. Use only trusted authorized proxies, protect config files and management access, and avoid publishing config exports. Do not rely on plaintext HTTP for confidential proxy authentication.

A failed proxy connection does not silently fall back to direct for that peer. Other peers and automatic P2P paths remain unchanged. No TLS-to-proxy, SOCKS5, TCP Fast Open, automatic throughput-based routing, or hot-reload of proxy profiles yet. Restart the affected instance after changing a profile. A successful CONNECT handshake does not prove a bandwidth improvement.

## Validation

Use GitHub Actions to build/test; no release artifacts are published from this feature branch. Validate Core, Web/Tauri config round trips, Android VPN socket protection and Docker/Android end-to-end traffic using an authorized controlled relay before merging.
