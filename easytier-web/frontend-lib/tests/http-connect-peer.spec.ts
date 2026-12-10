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
