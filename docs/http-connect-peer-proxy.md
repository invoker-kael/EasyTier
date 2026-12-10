# Experimental per-peer HTTP CONNECT

This feature is opt-in, for an authorized ordinary HTTP forward proxy that permits CONNECT to the configured EasyTier TCP listener. It does not change the virtual network, subnet advertisements, authentication, or encryption settings. The receiving EasyTier peer does not require the feature.

## GUI

Under Initial nodes, select TCP and enter the EasyTier peer host and port. Fill the optional HTTP CONNECT upstream proxy field. The same shared frontend component serves the Web and Tauri GUI. Leave the field empty to use the existing direct connection.

## TOML

```toml
[[peer]]
uri = "tcp://home.example.com:11010?http_proxy=http%3A%2F%2Fproxy.example.com%3A8080"
```

The proxy URL is percent-encoded as the value of the `http_proxy` query parameter. It is not a new listener protocol. Never put credentials or sensitive HTTP headers into the peer URI, since peer URLs are shown in diagnostics.

The initial implementation supports plain HTTP/1.0 or HTTP/1.1 CONNECT and a normal Host header. TLS to the proxy, authentication/custom headers, automatic bandwidth-based selection, and SOCKS5 are not implemented. A failed proxy connection does not silently fall back to direct for this peer URI. Other existing peers and automatic P2P paths remain unchanged; disable or isolate those only when deliberately testing the proxied path. Do not use an unapproved proxy.

## Validation

`cargo test -p easytier-core --locked connectivity::manual::http_proxy::tests`

`pnpm --filter easytier-frontend-lib build`

Run compilation in GitHub Actions. Validate Android VPN socket protection, Docker and Android builds, peer UI round-tripping, and end-to-end traffic with a controlled forward proxy before merging or releasing. A successful HTTP CONNECT handshake is not proof of bandwidth improvement.
