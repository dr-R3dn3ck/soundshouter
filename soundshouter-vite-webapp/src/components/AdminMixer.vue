<script setup>
// Admin: mixer. Main volume (sounds and music), sounds, music, and how far the music
// goes down while a sound plays. Changes apply right away, also to playing sounds.
import { ref, onMounted, onBeforeUnmount } from 'vue'
import axios from '../js/axios'

const props = defineProps({
  // function returning the admin headers
  headers: { type: Function, required: true },
  // one column (side panel)
  compact: { type: Boolean, default: false },
})

const mixer = ref(null)
const error = ref('')
let timer = null
let pending = {}

const CHANNELS = [
  { key: 'master', label: 'Hauptlautstärke', hint: 'Sounds und Musik' },
  { key: 'sounds', label: 'Sounds', hint: 'SHOUTs, Buttons, Spiele' },
  { key: 'music', label: 'Musik', hint: 'Party-Modus', party: true },
  { key: 'duck', label: 'Musik bei Sounds', hint: '100 % = nicht leiser', party: true },
]

async function load() {
  try {
    mixer.value = (await axios.get('/api/v1/admin/mixer', { headers: props.headers() })).data
  } catch {
    error.value = 'Das Mischpult konnte nicht geladen werden.'
  }
}

function change(key, value) {
  mixer.value = { ...mixer.value, [key]: Number(value) }
  pending[key] = Number(value)
  clearTimeout(timer)
  timer = setTimeout(send, 150)
}

async function send() {
  const body = pending
  pending = {}
  try {
    error.value = ''
    mixer.value = (await axios.put('/api/v1/admin/mixer', body, { headers: props.headers() })).data
  } catch {
    error.value = 'Die Lautstärke konnte nicht gesetzt werden.'
  }
}

onMounted(load)
onBeforeUnmount(() => { clearTimeout(timer); if (Object.keys(pending).length) send() })
defineExpose({ send })
</script>

<template>
  <section class="mt-4 bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4" aria-label="Mischpult" data-testid="admin-mixer">
    <p class="font-mono text-sm text-ink-muted">&gt; mischpult</p>
    <div v-if="mixer" class="mt-2 grid gap-x-6 gap-y-3" :class="compact ? '' : 'sm:grid-cols-2'">
      <template v-for="ch in CHANNELS" :key="ch.key">
        <div v-if="!ch.party || mixer.duck !== null" class="flex flex-col gap-1">
          <label :for="`mix-${ch.key}`" class="flex items-baseline justify-between gap-2 text-sm">
            <span class="text-ink font-bold">{{ ch.label }} <span class="font-normal text-xs text-ink-muted">· {{ ch.hint }}</span></span>
            <span class="font-mono text-cyan" :data-testid="`mix-value-${ch.key}`">{{ mixer[ch.key] === null ? '–' : mixer[ch.key] + ' %' }}</span>
          </label>
          <input :id="`mix-${ch.key}`" type="range" min="0" max="100" step="1" class="accent-[var(--color-magenta)] h-8"
            :value="mixer[ch.key] ?? 0" :disabled="mixer[ch.key] === null"
            @input="change(ch.key, $event.target.value)" />
          <p v-if="mixer[ch.key] === null" class="text-xs text-ink-muted">wartet, bis der Player seine Lautstärke meldet</p>
        </div>
      </template>
    </div>
    <p v-if="error" class="mt-2 font-mono text-sm text-magenta" role="alert">{{ error }}</p>
  </section>
</template>
