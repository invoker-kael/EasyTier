import { describe, expect, it } from 'vitest'
import { DEFAULT_NETWORK_CONFIG, normalizeNetworkConfig, toBackendNetworkConfig } from '../src/types/network'

const direct = 'tcp://home.example.com:11010'
const proxied = direct + '?http_proxy=http%3A%2F%2Fproxy.example.com%3A8080'

describe('HTTP CONNECT peer configuration', () => {
  it('preserves the explicit proxy through backend serialization and reload', () => {
    const config = { ...DEFAULT_NETWORK_CONFIG(), peer_urls: [proxied] }
    const backend = toBackendNetworkConfig(config)
    expect(backend.peer_urls).toEqual([proxied])
    expect(backend.peers?.[0]?.uri).toBe(proxied)
    expect(normalizeNetworkConfig(backend).peer_urls).toEqual([proxied])
  })

  it('keeps a pinned peer identity when the proxy setting changes', () => {
    const config = {
      ...DEFAULT_NETWORK_CONFIG(),
      peer_urls: [proxied],
      peers: [{ uri: direct, peer_public_key: 'example-pinned-key' }],
    }
    const backend = toBackendNetworkConfig(config)
    expect(backend.peers?.[0]).toMatchObject({ uri: proxied, peer_public_key: 'example-pinned-key' })
    const restored = normalizeNetworkConfig(backend)
    restored.peer_urls = [direct]
    expect(toBackendNetworkConfig(restored).peers?.[0])
      .toMatchObject({ uri: direct, peer_public_key: 'example-pinned-key' })
  })
})
 
describe('named upstream proxy profiles', () => {
  it('round trips profiles and preserves the peer key when switching transport', () => {
    const uri = direct + '?upstream_proxy=relay-1'
    const config = {
      ...DEFAULT_NETWORK_CONFIG(),
      upstream_proxy: [{ name: 'relay-1', server: 'proxy.example.com', port: 8080, headers: { Host: 'proxy.example.com:8080', 'X-Example': 'example-value' } }],
      peer_urls: [uri],
      peers: [{ uri: direct, peer_public_key: 'example-pinned-key' }],
    }
    const backend = toBackendNetworkConfig(config)
    expect(backend.upstream_proxy).toEqual(config.upstream_proxy)
    expect(backend.peers?.[0]).toMatchObject({ uri, peer_public_key: 'example-pinned-key' })
    const restored = normalizeNetworkConfig(backend)
    expect(restored.upstream_proxy).toEqual(config.upstream_proxy)
    expect(restored.peer_urls).toEqual([uri])
    restored.peer_urls = [direct]
    expect(toBackendNetworkConfig(restored).peers?.[0]).toMatchObject({ uri: direct, peer_public_key: 'example-pinned-key' })
  })
})

describe('multi-protocol upstream proxies', () => {
  it('round trips protocol, credentials and explicit insecure TLS opt-in', () => {
    const config = {
      ...DEFAULT_NETWORK_CONFIG(),
      upstream_proxy: [
        { name: 'tls', type: 'https', server: 'proxy.example.com', port: 443, headers: { Host: 'proxy.example.com' }, tls_server_name: 'proxy.example.com', allow_insecure: true },
        { name: 'socks', type: 'socks5', server: 'proxy.example.com', port: 1080, headers: {}, username: 'fixture', password: 'fixture-password' },
        { name: 'socks4', type: 'socks4', server: 'proxy.example.com', port: 1080, headers: {}, user_id: 'fixture' },
        { name: 'socks4a', type: 'socks4a', server: 'proxy.example.com', port: 1080, headers: {} },
      ],
      peer_urls: [direct + '?upstream_proxy=tls'],
    }
    expect(normalizeNetworkConfig(toBackendNetworkConfig(config)).upstream_proxy).toEqual(config.upstream_proxy)
  })
})
