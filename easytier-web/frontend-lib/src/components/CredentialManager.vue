<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Button, Checkbox, Dialog, InputNumber, InputText, Message, Password } from 'primevue'
import type { CredentialCreated, CredentialEntry, CredentialRequest, RemoteClient } from '../modules/api'
import type { NetworkConfig, NetworkInstance } from '../types/network'
const props = defineProps<{ instance: NetworkInstance, api: RemoteClient, config: NetworkConfig, readonly?: boolean }>()
const emit = defineEmits(['close'])
const { t } = useI18n()
const entries = ref<CredentialEntry[]>([])
const busy = ref(false)
const ready = ref(false)
const error = ref('')
const search = ref('')
const mode = ref<'generate' | 'import' | null>(null)
const id = ref('')
const hours = ref<number>(24)
const reusable = ref(false)
const relay = ref(false)
const groups = ref('')
const cidrs = ref('')
const secret = ref('')
const created = ref<CredentialCreated>()
const revokeId = ref('')
const copied = ref(false)
const split = (s: string) => [...new Set(s.split(',').map(v => v.trim()).filter(Boolean))]
const filtered = computed(() => entries.value.filter(e => e.credential_id.toLowerCase().includes(search.value.trim().toLowerCase())))
const credentialNode = computed(() => !!props.config.credential_secret)
const writable = computed(() => !props.readonly && !credentialNode.value && !!props.config.credential_file?.trim())
const valid = computed(() => /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}$/.test(id.value.trim())
  && !entries.value.some(e => e.credential_id === id.value.trim())
  && Number.isSafeInteger(hours.value) && hours.value >= 1 && hours.value <= 8760
  && (mode.value !== 'import' || /^[A-Za-z0-9+/]{43}=$/.test(secret.value.trim())))
const expiry = (e: { expiry_unix: number | string }) => new Date(Number(e.expiry_unix) * 1000).toLocaleString()
async function call(request: CredentialRequest) {
  if (!props.api.credential_manage) throw new Error('Credential RPC unavailable')
  return props.api.credential_manage(props.instance.instance_id, request)
}
async function refresh() {
  busy.value = true; error.value = ''
  try {
    entries.value = (await call({ action: 'list' })).credentials ?? []
    ready.value = true
  } catch {
    ready.value = false; error.value = t('credential_manager.load_error')
  } finally { busy.value = false }
}
function open(action: 'generate' | 'import') {
  mode.value = action; id.value = ''; hours.value = 24; reusable.value = false; relay.value = false
  groups.value = ''; cidrs.value = ''; secret.value = ''; created.value = undefined
  revokeId.value = ''; copied.value = false; error.value = ''
}
async function save() {
  if (!mode.value || !valid.value || !writable.value || busy.value || !ready.value) return
  busy.value = true; error.value = ''
  const grant = { credential_id: id.value.trim(), groups: split(groups.value), allowed_proxy_cidrs: split(cidrs.value), allow_relay: relay.value, reusable: reusable.value }
  try {
    const response = mode.value === 'generate'
      ? await call({ action: 'generate', ...grant, ttl_seconds: hours.value * 3600 })
      : await call({ action: 'import', ...grant, credential_secret: secret.value.trim(), expiry_unix: Math.floor(Date.now() / 1000) + hours.value * 3600 })
    if (mode.value === 'generate' && !response.created?.credential_secret) throw new Error('missing credential')
    if (mode.value === 'import' && !response.success) throw new Error('not imported')
    created.value = response.created; secret.value = ''; mode.value = null
    await refresh()
  } catch { error.value = t('credential_manager.mutation_error') }
  finally { busy.value = false }
}
async function revoke() {
  if (!revokeId.value || !writable.value || busy.value || !ready.value) return
  busy.value = true; error.value = ''
  try {
    if (!(await call({ action: 'revoke', credential_id: revokeId.value })).success) throw new Error('not revoked')
    revokeId.value = ''; created.value = undefined; await refresh()
  } catch { error.value = t('credential_manager.mutation_error') }
  finally { busy.value = false }
}
async function copy() {
  if (!created.value) return
  try { await navigator.clipboard.writeText(created.value.credential_secret); copied.value = true }
  catch { copied.value = false }
}
function close() {
  secret.value = ''; created.value = undefined; emit('close')
}
onMounted(refresh)
</script>
<template>
  <Dialog :visible="true" modal :header="t('credential_manager.title')" :style="{ width: '48rem', maxWidth: '96vw' }" @update:visible="close">
    <div class="flex flex-col gap-3">
      <div class="text-sm break-all">{{ t('credential_manager.storage') }}: {{ config.credential_file || '—' }}</div>
      <Message v-if="credentialNode" severity="warn">{{ t('credential_manager.credential_node') }}</Message>
      <Message v-else-if="readonly" severity="info">{{ t('credential_manager.readonly') }}</Message>
      <Message v-else-if="!writable" severity="warn">{{ t('credential_manager.storage_hint') }}</Message>
      <Message v-if="error" severity="error">{{ error }}</Message>
      <div class="flex flex-wrap gap-2 items-center">
        <InputText v-model="search" :placeholder="t('credential_manager.search')" class="grow min-w-0" />
        <Button icon="pi pi-refresh" :loading="busy" :label="t('credential_manager.refresh')" @click="refresh" />
        <Button icon="pi pi-plus" :label="t('credential_manager.generate')" :disabled="!ready || !writable || busy" @click="open('generate')" />
        <Button icon="pi pi-upload" severity="secondary" :label="t('credential_manager.import')" :disabled="!ready || !writable || busy" @click="open('import')" />
      </div>
      <div v-if="created" class="border rounded p-3 flex flex-col gap-2">
        <strong>{{ t('credential_manager.created') }}: {{ created.credential_id }}</strong>
        <Password :model-value="created.credential_secret" readonly toggleMask :feedback="false" fluid />
        <Button :label="t('credential_manager.copy')" icon="pi pi-copy" @click="copy" />
        <small v-if="copied">{{ t('credential_manager.copied') }}</small>
        <small>{{ t('credential_manager.secret_hint') }}</small>
        <Button :label="t('credential_manager.dismiss')" text @click="created = undefined" />
      </div>
      <div v-if="mode" class="border rounded p-3 flex flex-col gap-2">
        <label for="cm-id">{{ t('credential_manager.name') }}</label>
        <InputText id="cm-id" v-model="id" placeholder="Guest-Phone" />
        <label for="cm-hours">{{ t('credential_manager.hours') }}</label>
        <div class="flex flex-wrap gap-2">
          <Button v-for="h in [1, 24, 168, 720]" :key="h" size="small" :label="h + ' h'" :outlined="hours !== h" @click="hours = h" />
        </div>
        <InputNumber input-id="cm-hours" v-model="hours" :min="1" :max="8760" :use-grouping="false" fluid />
        <template v-if="mode === 'import'">
          <label for="cm-secret">{{ t('credential_manager.secret') }}</label>
          <Password input-id="cm-secret" v-model="secret" :feedback="false" toggleMask fluid />
        </template>
        <div class="flex gap-2 items-center"><Checkbox input-id="cm-reuse" v-model="reusable" binary /><label for="cm-reuse">{{ t('credential_manager.reuse') }}</label></div>
        <div class="flex gap-2 items-center"><Checkbox input-id="cm-relay" v-model="relay" binary /><label for="cm-relay">{{ t('credential_manager.relay') }}</label></div>
        <details>
          <summary class="cursor-pointer">{{ t('credential_manager.advanced') }}</summary>
          <div class="flex flex-col gap-2 mt-2">
            <label for="cm-groups">ACL Groups</label><InputText id="cm-groups" v-model="groups" placeholder="guest, restricted" />
            <label for="cm-cidrs">{{ t('credential_manager.cidrs') }}</label><InputText id="cm-cidrs" v-model="cidrs" placeholder="192.168.2.0/24" />
          </div>
        </details>
        <div class="flex gap-2 justify-end">
          <Button :label="t('credential_manager.dismiss')" severity="secondary" @click="mode = null; secret = ''" />
          <Button :label="t(mode === 'generate' ? 'credential_manager.generate' : 'credential_manager.import')" :disabled="!valid || busy || !writable" @click="save" />
        </div>
      </div>
      <small>{{ t('credential_manager.scope') }}</small>
      <div v-if="ready && !filtered.length" class="text-sm text-surface-500">{{ t('credential_manager.empty') }}</div>
      <div v-for="entry in filtered" :key="entry.credential_id" class="border rounded p-3 flex flex-col gap-1">
        <strong class="break-all">{{ entry.credential_id }}</strong>
        <small>{{ t('credential_manager.expiry') }}: {{ expiry(entry) }}</small>
        <small>{{ t('credential_manager.reuse') }}: {{ entry.reusable !== false ? '✓' : '–' }} · {{ t('credential_manager.relay') }}: {{ entry.allow_relay ? '✓' : '–' }}</small>
        <small>ACL: {{ entry.groups?.join(', ') || '–' }} · CIDR: {{ entry.allowed_proxy_cidrs?.join(', ') || '–' }}</small>
        <div v-if="revokeId === entry.credential_id" class="flex flex-wrap gap-2 items-center">
          <span>{{ t('credential_manager.confirm') }}</span>
          <Button severity="danger" :label="t('credential_manager.revoke')" :disabled="busy" @click="revoke" />
          <Button text :label="t('credential_manager.dismiss')" @click="revokeId = ''" />
        </div>
        <Button v-else-if="writable" class="self-end" severity="danger" text :label="t('credential_manager.revoke')" :disabled="busy || !ready" @click="revokeId = entry.credential_id" />
      </div>
    </div>
  </Dialog>
</template>
