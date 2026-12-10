<script setup lang="ts">
import { Button, InputNumber, InputText, Password } from 'primevue'
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { UpstreamProxyConfig } from '../generated/proto/api_manage'

const { t } = useI18n()
const profiles = defineModel<UpstreamProxyConfig[]>({ required: true })
const peers = defineModel<string[]>('peerUrls', { required: true })
const error = ref('')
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
    profiles.value.splice(index, 1)
    error.value = ''
}
const validHeader = (name: string) =>
    /^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/.test(name) &&
    !['host', 'content-length', 'transfer-encoding', 'trailer', 'upgrade', 'expect', 'connection'].includes(name.toLowerCase())
const addHeader = (profile: UpstreamProxyConfig) => {
    profile.headers ??= {}
    let n = 1
    while (Object.keys(profile.headers).some(k => k.toLowerCase() === `x-header-${n}`)) n++
    profile.headers[`X-Header-${n}`] = ''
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
                <InputText :model-value="header" class="grow min-w-0" :aria-label="t('upstream_proxy_header_name')" @blur="renameHeader(profile, header, ($event.target as HTMLInputElement).value)" />
                <Password v-model="profile.headers[header]" :feedback="false" toggleMask :aria-label="t('upstream_proxy_header_value')" class="grow min-w-0" fluid />
                <Button icon="pi pi-trash" severity="danger" text :aria-label="t('upstream_proxy_remove')" @click="delete profile.headers[header]" />
            </div>
        </div>
    </div>
</template>
