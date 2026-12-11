<script setup lang="ts">
import { Button, Checkbox, InputNumber, InputText, Password, Select } from 'primevue'
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { UpstreamProxyConfig } from '../generated/proto/api_manage'

const { t } = useI18n()
const profiles = defineModel<UpstreamProxyConfig[]>({ required: true })
const peers = defineModel<string[]>('peerUrls', { required: true })
const error = ref('')
const expanded = ref(false)
const activeProfile = ref<number | null>(null)
const toggleProfile = (index: number) => {
    activeProfile.value = activeProfile.value === index ? null : index
}
type HeaderDraft = { id: number; profile: UpstreamProxyConfig; name: string; value: string }
const drafts = ref<HeaderDraft[]>([])
let nextDraftId = 0
const headerDrafts = (profile: UpstreamProxyConfig) => drafts.value.filter(d => d.profile === profile)
const removeDraft = (id: number) => {
    drafts.value = drafts.value.filter(d => d.id !== id)
}
const headerValuePlaceholder = (name: string) => {
    switch (name.trim().toLowerCase()) {
        case 'host': return 'proxy.example.com'
        case 'proxy-authorization': return 'Basic <base64-credentials>'
        case 'authorization': return 'Bearer <token>'
        case 'proxy-connection': return 'Keep-Alive'
        case 'user-agent': return 'MyClient/1.0'
        case 'x-t5-auth': return 'Your authorized token'
        default: return 'Header value / token'
    }
}
const protocols = [
    { label: 'HTTP CONNECT', value: 'http' },
    { label: 'HTTPS CONNECT', value: 'https' },
    { label: 'SOCKS5', value: 'socks5' },
    { label: 'SOCKS4', value: 'socks4' },
    { label: 'SOCKS4a', value: 'socks4a' },
]
const kind = (profile: UpstreamProxyConfig) => profile.type || 'http'
const isHttp = (profile: UpstreamProxyConfig) => ['http', 'https'].includes(kind(profile))
const isSocks4 = (profile: UpstreamProxyConfig) => ['socks4', 'socks4a'].includes(kind(profile))
const authEnabled = (profile: UpstreamProxyConfig) => profile.username !== undefined || profile.password !== undefined
const setAuth = (profile: UpstreamProxyConfig, enabled: boolean) => {
    profile.username = enabled ? (profile.username ?? '') : undefined
    profile.password = enabled ? (profile.password ?? '') : undefined
}
const suggestedPort = (protocol: string) => protocol === 'http' ? 8080 : protocol === 'https' ? 443 : 1080
const setProtocol = (profile: UpstreamProxyConfig, next: string) => {
    const previous = kind(profile)
    if (previous === next) return
    const clearHeaders = !['http', 'https'].includes(next) && Object.keys(profile.headers || {}).length > 0
    const clearAuth = ['socks4', 'socks4a'].includes(next) && authEnabled(profile)
    const clearUserId = !['socks4', 'socks4a'].includes(next) && !!profile.user_id
    const clearTls = next !== 'https' && (!!profile.tls_server_name || !!profile.allow_insecure)
    if ((clearHeaders || clearAuth || clearUserId || clearTls) && !window.confirm(t('upstream_proxy_switch_confirm'))) return
    if (!['http', 'https'].includes(next)) {
        profile.headers = {}
        drafts.value = drafts.value.filter(d => d.profile !== profile)
    }
    if (['socks4', 'socks4a'].includes(next)) setAuth(profile, false)
    else profile.user_id = undefined
    if (next !== 'https') {
        profile.tls_server_name = undefined
        profile.allow_insecure = undefined
    }
    if (profile.port === suggestedPort(previous)) profile.port = suggestedPort(next)
    profile.type = next
}
const addProfile = () => {
    let n = 1
    while (profiles.value.some(p => p.name === `proxy-${n}`)) n++
    profiles.value.push({ name: `proxy-${n}`, server: '', port: 8080, headers: {} })
    expanded.value = true
    activeProfile.value = profiles.value.length - 1
}
const references = (name: string) => peers.value.some(uri => {
    try { return new URL(uri).searchParams.get('upstream_proxy') === name } catch { return false }
})
const renameProfile = (profile: UpstreamProxyConfig, name: string) => {
    const next = name.trim()
    if (!/^[A-Za-z0-9_-]{1,64}$/.test(next) || profiles.value.some(p => p !== profile && p.name === next)) {
        error.value = t('upstream_proxy_invalid_name')
        return
    }
    const old = profile.name
    peers.value = peers.value.map(uri => {
        try {
            const url = new URL(uri)
            if (url.searchParams.get('upstream_proxy') !== old) return uri
            url.searchParams.set('upstream_proxy', next)
            return url.toString()
        } catch { return uri }
    })
    profile.name = next
    error.value = ''
}
const removeProfile = (index: number) => {
    const profile = profiles.value[index]
    if (references(profile.name)) {
        error.value = t('upstream_proxy_in_use')
        return
    }
    drafts.value = drafts.value.filter(d => d.profile !== profile)
    profiles.value.splice(index, 1)
    if (activeProfile.value === index) activeProfile.value = null
    else if (activeProfile.value !== null && activeProfile.value > index) activeProfile.value--
    error.value = ''
}
const validHeader = (name: string) =>
    /^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/.test(name) &&
    !['content-length', 'transfer-encoding', 'trailer', 'upgrade', 'expect', 'connection'].includes(name.toLowerCase())
const addHeader = (profile: UpstreamProxyConfig) => {
    drafts.value.push({ id: nextDraftId++, profile, name: '', value: '' })
}
const commitDraft = (draft: HeaderDraft, explicit = false) => {
    const name = draft.name.trim()
    if (!drafts.value.some(d => d.id === draft.id)) return
    if (!explicit && (!name || !draft.value)) return
    draft.profile.headers ??= {}
    if (!validHeader(name) || Object.keys(draft.profile.headers).some(k => k.toLowerCase() === name.toLowerCase())) {
        error.value = t('upstream_proxy_invalid_header')
        return
    }
    draft.profile.headers[name] = draft.value
    removeDraft(draft.id)
    error.value = ''
}
const renameHeader = (profile: UpstreamProxyConfig, old: string, raw: string) => {
    const name = raw.trim()
    if (!validHeader(name) || Object.keys(profile.headers).some(k => k !== old && k.toLowerCase() === name.toLowerCase())) {
        error.value = t('upstream_proxy_invalid_header')
        return
    }
    if (name !== old) {
        const value = profile.headers[old]
        delete profile.headers[old]
        profile.headers[name] = value
    }
    error.value = ''
}
const headerEntries = (profile: UpstreamProxyConfig) => Object.keys(profile.headers || {})
</script>

<template>
    <section class="proxy-panel mt-2 min-w-0">
        <button type="button" class="proxy-toggle" :aria-expanded="expanded" data-testid="upstream-proxy-toggle"
            @click="expanded = !expanded">
            <i class="pi pi-server proxy-icon" aria-hidden="true"></i>
            <span class="font-medium grow min-w-0 text-left">{{ t('upstream_proxy_profiles') }}</span>
            <span class="proxy-count">{{ profiles.length }}</span>
            <i :class="expanded ? 'pi pi-chevron-up' : 'pi pi-chevron-down'" aria-hidden="true"></i>
        </button>
        <small v-if="error" class="block px-3 pb-2 text-red-500" role="alert">{{ error }}</small>
        <div v-show="expanded" class="proxy-body flex flex-col gap-3" data-testid="upstream-proxy-body">
            <small class="proxy-muted leading-relaxed">{{ t('upstream_proxy_profiles_help') }}</small>
            <div v-for="(profile, index) in profiles" :key="index" class="proxy-profile min-w-0">
                <div class="flex items-center gap-1">
                    <button type="button" class="proxy-toggle min-w-0 grow" :aria-expanded="activeProfile === index"
                        data-testid="upstream-proxy-profile-toggle" @click="toggleProfile(index)">
                        <span class="flex flex-col gap-1 min-w-0 grow text-left">
                            <span class="font-medium truncate">{{ profile.name }}</span>
                            <span class="proxy-muted text-xs truncate">{{ profile.server || 'proxy.example.com' }}:{{ profile.port }}</span>
                        </span>
                        <span class="proxy-protocol">{{ protocols.find(p => p.value === kind(profile))?.label || kind(profile) }}</span>
                        <i :class="activeProfile === index ? 'pi pi-chevron-up' : 'pi pi-chevron-down'" aria-hidden="true"></i>
                    </button>
                    <Button icon="pi pi-trash" severity="danger" text :aria-label="t('upstream_proxy_remove')" @click="removeProfile(index)" />
                </div>
                <div v-show="activeProfile === index" class="proxy-body flex flex-col gap-3" data-testid="upstream-proxy-profile-body">
                    <div class="flex items-end gap-2">
                        <div class="flex flex-col gap-1 grow min-w-0">
                            <label>{{ t('upstream_proxy_name') }}</label>
                            <InputText :model-value="profile.name" fluid @blur="renameProfile(profile, ($event.target as HTMLInputElement).value)" />
                        </div>
                    </div>
                    <div class="flex flex-col gap-1">
                        <label>{{ t('upstream_proxy_protocol') }}</label>
                        <Select :model-value="kind(profile)" :options="protocols" option-label="label" option-value="value"
                            fluid @update:model-value="setProtocol(profile, $event)" />
                    </div>
                    <div class="flex gap-2 flex-wrap">
                        <div class="flex flex-col grow min-w-0 gap-1">
                            <label>{{ t('upstream_proxy_server') }}</label>
                            <InputText v-model="profile.server" placeholder="proxy.example.com" fluid />
                        </div>
                        <div class="flex flex-col gap-1 w-28">
                            <label>{{ t('port') }}</label>
                            <InputNumber :model-value="profile.port" :min="1" :max="65535" :format="false" fluid @update:model-value="profile.port = $event ?? 0" />
                        </div>
                    </div>
                    <template v-if="!isSocks4(profile)">
                        <label class="flex items-center gap-2">
                            <Checkbox :model-value="authEnabled(profile)" binary @update:model-value="setAuth(profile, $event === true)" />
                            {{ t('upstream_proxy_auth') }}
                        </label>
                        <div v-if="authEnabled(profile)" class="flex flex-col gap-2">
                            <label>{{ t('upstream_proxy_username') }}</label>
                            <InputText v-model="profile.username" placeholder="Username" fluid />
                            <label>{{ t('upstream_proxy_password') }}</label>
                            <Password v-model="profile.password" placeholder="Password" :feedback="false" toggleMask fluid />
                        </div>
                    </template>
                    <template v-else>
                        <label>{{ t('upstream_proxy_user_id') }}</label>
                        <InputText :model-value="profile.user_id" placeholder="Optional user ID" fluid
                            @update:model-value="profile.user_id = $event || undefined" />
                        <small>{{ t(kind(profile) === 'socks4' ? 'upstream_proxy_socks4_dns' : 'upstream_proxy_socks4a_dns') }}</small>
                    </template>
                    <template v-if="kind(profile) === 'https'">
                        <label>{{ t('upstream_proxy_tls_server_name') }}</label>
                        <InputText :model-value="profile.tls_server_name" :placeholder="profile.server || 'proxy.example.com'" fluid
                            @update:model-value="profile.tls_server_name = $event || undefined" />
                        <label class="flex items-center gap-2">
                            <Checkbox :model-value="profile.allow_insecure === true" binary
                                @update:model-value="profile.allow_insecure = $event === true ? true : undefined" />
                            {{ t('upstream_proxy_allow_insecure') }}
                        </label>
                        <small v-if="profile.allow_insecure" class="text-orange-500">{{ t('upstream_proxy_insecure_warning') }}</small>
                    </template>
                    <template v-if="isHttp(profile)">
                    <div class="flex justify-between items-center gap-2">
                        <label>{{ t('upstream_proxy_headers') }}</label>
                        <Button :label="t('upstream_proxy_add_header')" icon="pi pi-plus" size="small" text @click="addHeader(profile)" />
                    </div>
                    <small>{{ t('upstream_proxy_headers_help') }}</small>
                    <div v-for="(header, headerIndex) in headerEntries(profile)" :key="headerIndex" class="flex gap-2 items-center flex-wrap">
                        <InputText :model-value="header" placeholder="Host / X-Custom-Header" class="grow min-w-0" :aria-label="t('upstream_proxy_header_name')" @blur="renameHeader(profile, header, ($event.target as HTMLInputElement).value)" />
                        <Password v-model="profile.headers[header]" :placeholder="headerValuePlaceholder(header)" :feedback="false" toggleMask :aria-label="t('upstream_proxy_header_value')" class="grow min-w-0" fluid />
                        <Button icon="pi pi-trash" severity="danger" text :aria-label="t('upstream_proxy_remove')" @click="delete profile.headers[header]" />
                    </div>
                    <div v-for="draft in headerDrafts(profile)" :key="'draft-' + draft.id" class="flex gap-2 items-center flex-wrap">
                        <InputText v-model="draft.name" placeholder="Host / X-Custom-Header" class="grow min-w-0"
                            :aria-label="t('upstream_proxy_header_name')" @blur="commitDraft(draft)" @keyup.enter="commitDraft(draft, true)" />
                        <Password v-model="draft.value" :placeholder="headerValuePlaceholder(draft.name)" :feedback="false" toggleMask
                            :aria-label="t('upstream_proxy_header_value')" class="grow min-w-0" fluid @blur="commitDraft(draft)" @keyup.enter="commitDraft(draft, true)" />
                        <Button icon="pi pi-check" text :aria-label="t('web.common.confirm')" @click="commitDraft(draft, true)" />
                        <Button icon="pi pi-trash" severity="danger" text :aria-label="t('upstream_proxy_remove')" @click="removeDraft(draft.id)" />
                    </div>
                    </template>
                </div>
            </div>
            <Button :label="t('upstream_proxy_add')" icon="pi pi-plus" size="small" outlined
                data-testid="upstream-proxy-add" class="self-start" @click="addProfile" />
        </div>
    </section>
</template>

<style scoped>
.proxy-panel,
.proxy-profile {
    border: 1px solid var(--p-content-border-color);
    border-radius: 0.75rem;
    background: var(--p-content-background);
}
.proxy-toggle {
    display: flex;
    align-items: center;
    gap: 0.65rem;
    padding: 0.75rem;
    width: 100%;
    border-radius: 0.75rem;
    color: var(--p-content-color);
    transition: background-color 150ms ease;
}
.proxy-toggle:hover {
    background: var(--p-content-hover-background);
}
.proxy-toggle:focus-visible {
    outline: 2px solid var(--p-primary-color);
    outline-offset: -2px;
}
.proxy-body {
    border-top: 1px solid var(--p-content-border-color);
    padding: 0.75rem;
}
.proxy-muted {
    color: var(--p-text-muted-color);
}
.proxy-icon {
    color: var(--p-primary-color);
}
.proxy-count,
.proxy-protocol {
    flex-shrink: 0;
    font-size: 0.75rem;
    background: var(--p-content-hover-background);
    border: 1px solid var(--p-content-border-color);
    border-radius: 0.375rem;
    padding: 0.2rem 0.4rem;
}
@media (max-width: 420px) {
    .proxy-protocol {
        max-width: 5.5rem;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
}
</style>
