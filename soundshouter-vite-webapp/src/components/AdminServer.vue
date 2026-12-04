<script setup>
// Admin: pause/resume playback and shut the server down.
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import axios from '../js/axios'
import { paused } from '../js/status.js'

const props = defineProps({
    // function returning the admin headers
    headers: { type: Function, required: true },
})

const status = ref(null)
const busy = ref(false)
const error = ref('')
const stopped = ref(false)
// "Server beenden" asks once more: the second click within a few seconds does it
const confirming = ref(false)
let confirmTimer = null

const playerText = computed(() => {
    if (!status.value) return '…'
    if (status.value.player === 'no_audio_device') return 'kein Audiogerät'
    if (status.value.player === 'starting') return 'startet'
    return 'bereit'
})

function take(data) {
    status.value = data
    paused.value = !!data.paused
}

async function load() {
    try {
        take((await axios.get('/api/v1/status')).data)
    } catch { /* the buttons report errors */ }
}

async function setPaused(value) {
    busy.value = true
    error.value = ''
    try {
        take((await axios.post(`/api/v1/admin/${value ? 'pause' : 'resume'}`, null, { headers: props.headers() })).data)
    } catch {
        error.value = value ? 'Pausieren hat nicht geklappt.' : 'Fortsetzen hat nicht geklappt.'
    } finally {
        busy.value = false
    }
}

async function shutdown() {
    if (!confirming.value) {
        confirming.value = true
        clearTimeout(confirmTimer)
        confirmTimer = setTimeout(() => { confirming.value = false }, 5000)
        return
    }
    clearTimeout(confirmTimer)
    confirming.value = false
    busy.value = true
    error.value = ''
    try {
        await axios.post('/api/v1/admin/shutdown', null, { headers: props.headers() })
        stopped.value = true
    } catch {
        error.value = 'Beenden hat nicht geklappt.'
    } finally {
        busy.value = false
    }
}

onMounted(load)
onBeforeUnmount(() => clearTimeout(confirmTimer))
</script>

<template>
    <section class="mt-4 bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4 flex flex-wrap items-center gap-3" aria-label="Server" data-testid="admin-server">
        <p v-if="stopped" class="font-mono text-sm text-magenta" role="status">Der Server fährt herunter. Starte ihn auf dem Rechner neu, um weiterzumachen.</p>
        <template v-else>
            <p class="font-mono text-sm text-ink-muted" data-testid="server-status">
                &gt; server:
                <span :class="paused ? 'text-magenta' : 'text-cyan'">{{ paused ? 'pausiert' : 'läuft' }}</span>
                <template v-if="status"> · player {{ playerText }} · queue {{ status.queue_connected ? 'verbunden' : 'getrennt' }} · {{ status.playing }} spielen</template>
            </p>
            <div class="flex flex-wrap gap-3 ms-auto">
                <button v-if="!paused" type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="busy" @click="setPaused(true)">❚❚ Pause</button>
                <button v-else type="button" class="ml-btn ml-btn--primary ml-btn--sm min-h-11" :disabled="busy" @click="setPaused(false)">▶ Fortsetzen</button>
                <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="busy" @click="shutdown"
                    :class="confirming ? 'border-magenta text-magenta' : ''">{{ confirming ? 'Wirklich beenden?' : 'Server beenden' }}</button>
            </div>
            <p v-if="error" class="basis-full font-mono text-sm text-magenta" role="alert">{{ error }}</p>
        </template>
    </section>
</template>
