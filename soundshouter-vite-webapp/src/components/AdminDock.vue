<script setup>
// Admin controls that can be opened in every view (settings button in the sidebar or
// the bottom bar): pause everything, start/stop/skip the music, mixer, waiting uploads.
import { ref, computed, watch, onMounted, onBeforeUnmount } from 'vue'
import axios from '../js/axios'
import { adminHeaders, pendingUploads } from '../js/admin.js'
import { paused } from '../js/status.js'
import { partyEnabled, partyVersion, fetchParty, partyErrorText } from '../js/party.js'
import AdminMixer from './AdminMixer.vue'

const emit = defineEmits(['close'])

const party = ref(null)
const busy = ref(false)
const error = ref('')
const panel = ref(null)

const track = computed(() => party.value?.now?.track || null)

async function loadParty() {
  if (!partyEnabled.value) return
  try { party.value = await fetchParty(axios) } catch { /* shown as unknown */ }
}

async function act(fn) {
  busy.value = true
  error.value = ''
  try { await fn() } catch (err) { error.value = partyErrorText(err) } finally { busy.value = false }
}

const setPaused = value => act(async () => {
  const { data } = await axios.post(`/api/v1/admin/${value ? 'pause' : 'resume'}`, null, { headers: adminHeaders() })
  paused.value = !!data.paused
})
const setStopped = stop => act(async () => {
  await axios.post(`/api/v1/admin/party/${stop ? 'stop' : 'play'}`, null, { headers: adminHeaders() })
  await loadParty()
})
const skip = () => act(() => axios.post('/api/v1/admin/party/skip', null, { headers: adminHeaders() }))

function onKey(e) { if (e.key === 'Escape') emit('close') }

onMounted(async () => {
  window.addEventListener('keydown', onKey)
  loadParty()
  if (pendingUploads.value === null) {
    try { pendingUploads.value = (await axios.get('/api/v1/admin/uploads', { headers: adminHeaders() })).data.length } catch { /* unknown */ }
  }
  panel.value?.focus()
})
onBeforeUnmount(() => window.removeEventListener('keydown', onKey))
watch(partyVersion, loadParty)
</script>

<template>
  <div class="fixed inset-0 z-50 flex justify-end" data-testid="admin-dock">
    <div class="absolute inset-0 bg-void/70" @click="emit('close')" aria-hidden="true"></div>
    <section ref="panel" tabindex="-1" role="dialog" aria-modal="true" aria-labelledby="dock-title"
      class="relative h-full w-full sm:w-[420px] overflow-y-auto bg-void border-l-2 border-line p-4 md:p-5 flex flex-col gap-4 outline-none">
      <div class="flex items-center justify-between gap-3">
        <div>
          <p class="ml-label text-xs">ADMIN // STEUERUNG</p>
          <h2 id="dock-title" class="font-bold text-ink text-xl mt-1">Steuerung</h2>
        </div>
        <button type="button" class="inline-flex items-center justify-center size-11 rounded-sm border-2 border-line-strong text-ink hover:border-cyan"
          aria-label="Steuerung schließen" @click="emit('close')">✕</button>
      </div>

      <a v-if="pendingUploads" href="#admin" @click="emit('close')" data-testid="dock-uploads"
        class="block px-4 py-3 rounded-md bg-malz text-on-accent font-mono text-sm font-bold shadow-[4px_4px_0_var(--color-on-accent)]">
        {{ pendingUploads === 1 ? '1 Sound wartet' : `${pendingUploads} Sounds warten` }} auf Freigabe →</a>

      <div class="bg-panel border-2 border-line rounded-md p-3 flex flex-col gap-3">
        <p class="font-mono text-sm text-ink-muted">&gt; soundshouter: <span :class="paused ? 'text-magenta' : 'text-cyan'">{{ paused ? 'pausiert' : 'läuft' }}</span></p>
        <button v-if="!paused" type="button" class="ml-btn ml-btn--ghost ml-btn--sm self-start" :disabled="busy" @click="setPaused(true)">❚❚ Alles pausieren</button>
        <button v-else type="button" class="ml-btn ml-btn--primary ml-btn--sm self-start" :disabled="busy" @click="setPaused(false)">▶ Fortsetzen</button>
      </div>

      <div v-if="partyEnabled" class="bg-panel border-2 border-line rounded-md p-3 flex flex-col gap-3" data-testid="dock-music">
        <p class="font-mono text-sm text-ink-muted truncate">&gt; musik:
          <span v-if="party && party.stopped" class="text-magenta">gestoppt</span>
          <span v-else-if="track" class="text-cyan">{{ track.artist }} – {{ track.title }}</span>
          <span v-else>still</span>
        </p>
        <div class="flex flex-wrap gap-2">
          <button v-if="party && party.stopped" type="button" class="ml-btn ml-btn--primary ml-btn--sm" :disabled="busy" @click="setStopped(false)">▶ Start</button>
          <button v-else type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="setStopped(true)">■ Stopp</button>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="skip">⏭ Skip</button>
        </div>
      </div>

      <AdminMixer :headers="adminHeaders" compact class="!mt-0" />
      <p v-if="error" class="font-mono text-sm text-magenta" role="alert">{{ error }}</p>
    </section>
  </div>
</template>
