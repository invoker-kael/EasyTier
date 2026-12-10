<script setup lang="ts">
import { Button, InputNumber, InputText, Password } from 'primevue'
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { UpstreamProxyConfig } from '../generated/proto/api_manage'

const { t } = useI18n()
const profiles = defineModel<UpstreamProxyConfig[]>({ required: true })
const peers = defineModel<string[]>('peerUrls', { required: true })
const error = ref('')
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
        default: return 'Header value / token'
    }
}
const addProfile = () => {
    let n = 1
    while (profiles.value.some(p => p.name === `proxy-${n}`)) n++
    profiles.value.push({ name: `proxy-${n}`, server: '', port: 8080, headers: {} })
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
    <div class="flex flex-col gap-3 border rounded p-3 mt-2">
        <div class="flex items-center justify-between gap-2 flex-wrap">
            <label class="font-medium">{{ t('upstream_proxy_profiles') }}</label>
            <Button :label="t('upstream_proxy_add')" icon="pi pi-plus" size="small" outlined @click="addProfile" />
        </div>
        <small>{{ t('upstream_proxy_profiles_help') }}</small>
        <small v-if="error" class="text-red-500" role="alert">{{ error }}</small>
        <div v-for="(profile, index) in profiles" :key="index" class="flex flex-col gap-2 border rounded p-3">
            <div class="flex items-end gap-2">
                <div class="flex flex-col gap-1 grow min-w-0">
                    <label>{{ t('upstream_proxy_name') }}</label>
                    <InputText :model-value="profile.name" fluid @blur="renameProfile(profile, ($event.target as HTMLInputElement).value)" />
                </div>
                <Button icon="pi pi-trash" severity="danger" text :aria-label="t('upstream_proxy_remove')" @click="removeProfile(index)" />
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
        </div>
    </div>
</template>
