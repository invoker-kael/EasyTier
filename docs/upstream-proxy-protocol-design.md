# Upstream proxy protocol expansion (design, not released)

## Scope
Preserve the existing HTTP CONNECT implementation and named per-peer profile reference. Add HTTPS CONNECT, SOCKS5 CONNECT, SOCKS4 and SOCKS4a. TCP only; no UDP ASSOCIATE, BIND, chain, automatic direct fallback or new process. Linux Docker, embedded Web, Android and TOML share one schema. Existing profiles without type remain HTTP CONNECT; legacy http_proxy query remains supported. No real credentials in examples.

## Profile schema
- name, server, port: existing fields. type defaults to http. Allowed: http, https, socks5, socks4, socks4a.
- http/https: optional username/password for Basic proxy authentication; custom headers preserve Host override. Reject duplicate Proxy-Authorization if generated Basic is configured. No header values in log or Debug.
- https: TLS to proxy (not to target), optional tls_server_name, verify trusted chain and hostname by default; allow_insecure = true explicitly opts out for trusted self-signed deployments; do not silently downgrade to HTTP. Reuse host protected sockets and existing rustls support. TLS verification must not be disabled by default.
- socks5: optional username/password (RFC 1929), otherwise no-auth. CONNECT supports domain (remote DNS), IPv4, IPv6. Never silently fall back to no-auth when credentials configured.
- socks4: optional user_id; target IPv4 only, resolve locally. socks4a: optional user_id; send domain for remote DNS, IPv4 literal supported, reject IPv6. No password.
- No credentials embedded in URLs. Validate protocol-specific fields; do not silently ignore incompatible populated fields.
- Resolve proxy underlay separately from target; reuse address-family fallback; no direct fallback. Preserve existing peer public key and explicit peer routing.

## Shared GUI
Name, protocol dropdown (HTTP CONNECT, HTTPS CONNECT, SOCKS5, SOCKS4, SOCKS4a), server, port. New profiles default to HTTP/8080; suggested HTTPS/443 and SOCKS/1080. Do not overwrite existing custom port without user action. Auth toggle and optional username/password for HTTP/HTTPS/SOCKS5; User ID for SOCKS4/4a; HTTPS SNI and TLS verification, with Allow insecure certificates unchecked. Headers visible only for HTTP/HTTPS. Existing profile values remain visible during editing; handle protocol changes explicitly so stale fields are not silently saved. Use the same Vue component in Web and Android.

Header fields use gray placeholders, not default values. Name: Host / X-Custom-Header. Value hints: Host -> proxy.example.com; Proxy-Authorization -> Basic <base64-credentials>; Authorization -> Bearer <token>; Proxy-Connection -> Keep-Alive; User-Agent -> MyClient/1.0; other -> Header value / token. Values masked with reveal toggle. Blank draft rows are not serialized; commit on blur after both fields entered, or explicit confirm. Preserve arbitrary validated headers; never insert sample values automatically.

## TOML examples
```toml
[[upstream_proxy]]
name = "relay-1"
type = "socks5"
server = "proxy.example.com"
port = 1080

[[peer]]
uri = "tcp://peer.example.com:11010?upstream_proxy=relay-1"
```

```toml
[[upstream_proxy]]
name = "relay-2"
type = "https"
server = "proxy.example.com"
port = 443
tls_server_name = "proxy.example.com"
allow_insecure = false
[upstream_proxy.headers]
Host = "proxy.example.com"
```

## Implementation and acceptance
1. Stabilize HTTP baseline on real Docker and Android. Do not cancel the current test run or change custom/latest.
2. Add typed fields and redaction in TOML, protobuf, both configuration conversion paths, Web persistence and RPC. Add tests for create/edit/stop/restart/delete, legacy configs, header spelling and credential redaction.
3. Add SOCKS5, SOCKS4/4a handshake fixtures (auth failure, response framing, remote DNS, IPv4/IPv6 as applicable); then TLS-protected CONNECT using verified TLS stream for all subsequent tunnel I/O. Reuse existing host VPN protection and tunnel framing. No new dependencies unless required and reviewed.
4. Enable GUI protocol options only when their runtime implementation is present. Test switching, serialization, placeholders, and mobile layout.
5. Build and publish only an isolated test release via GitHub Actions, after regression checks. Actual device connectivity remains a separate acceptance check.
