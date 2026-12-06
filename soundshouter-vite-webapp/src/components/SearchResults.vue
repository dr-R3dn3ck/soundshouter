<script setup>
// Results of the search at the top, in one panel: sounds (SHOUT right here) and, with
// party mode, music from the music service (request songs, open artists and albums in
// the party view).
import { ref, computed, watch, onBeforeUnmount } from 'vue'
import axios from '../js/axios'
import { sounds, categories, shoutNow } from '../js/data.js'
import { partyEnabled, partyIntent, searchSongs, requestSong, partyErrorText, formatTime, fetchParty } from '../js/party.js'
import { nick } from '../js/nick.js'
import PartyCover from './PartyCover.vue'

const props = defineProps({ query: { type: String, default: '' } })
const emit = defineEmits(['close'])

const SOUNDS = 6
const SONGS = 5

const q = computed(() => props.query.trim())
const soundHits = computed(() => {
  const t = q.value.toLowerCase()
  if (!t) return []
  return sounds.value.filter(s => s.name.toLowerCase().includes(t))
})
const categoryName = id => categories.value.find(c => c.id === id)?.name

const music = ref(null) // { items, artists, albums }
const musicError = ref('')
const loading = ref(false)
const queued = ref(new Set())
const shouted = ref(null)
const notice = ref('')
let timer = null
let seq = 0

async function loadQueued() {
  try {
    const st = await fetchParty(axios, nick.value)
    queued.value = new Set([...(st.queue || []).map(e => e.uri), ...(st.playing ? [st.playing.uri] : [])])
  } catch { /* only marks */ }
}

watch(q, value => {
  clearTimeout(timer)
  musicError.value = ''
  if (!partyEnabled.value || value.length < 2) { music.value = null; return }
  timer = setTimeout(async () => {
    const mine = ++seq
    loading.value = true
    try {
      const page = await searchSongs(axios, value, 0)
      if (mine === seq) music.value = page
    } catch (err) {
      if (mine === seq) { music.value = null; musicError.value = partyErrorText(err) }
    } finally {
      if (mine === seq) loading.value = false
    }
  }, 350)
}, { immediate: true })
if (partyEnabled.value) loadQueued()
onBeforeUnmount(() => clearTimeout(timer))

async function shout(s) {
  if (await shoutNow(s.id)) {
    shouted.value = s.id
    setTimeout(() => { if (shouted.value === s.id) shouted.value = null }, 900)
  }
}

async function wish(song) {
  try {
    const r = await requestSong(axios, song.uri)
    notice.value = r.duplicate ? `„${song.title}“ war schon gewünscht, dein Vote zählt.` : `„${song.title}“ ist in der Warteschlange.`
    queued.value = new Set([...queued.value, song.uri])
  } catch (err) {
    notice.value = partyErrorText(err)
  }
}

function openInParty(intent) {
  partyIntent.value = intent
  window.location.hash = 'party'
  emit('close')
}
</script>

<template>
  <div class="absolute z-50 mt-2 max-h-[75vh] overflow-y-auto bg-void border-2 border-line-strong rounded-md shadow-[6px_6px_0_var(--color-magenta-hot)] p-3 flex flex-col gap-3"
    role="region" aria-label="Suchergebnisse" data-testid="search-results">
    <!-- sounds -->
    <section aria-label="Sounds">
      <p class="ml-label text-xs">SOUNDS <span class="text-ink-muted">({{ soundHits.length }})</span></p>
      <p v-if="!soundHits.length" class="mt-1 font-mono text-xs text-ink-muted">// kein Sound gefunden</p>
      <ul class="mt-1 flex flex-col">
        <li v-for="s in soundHits.slice(0, SOUNDS)" :key="s.id" class="flex items-center gap-2 py-1 border-b border-line last:border-0">
          <span class="flex-1 min-w-0 truncate text-ink">{{ s.name }}</span>
          <span v-if="categoryName(s.category_id)" class="ml-tag ml-tag--cyan max-sm:hidden">{{ categoryName(s.category_id) }}</span>
          <span class="relative inline-flex">
            <button type="button" class="ml-shout ml-btn ml-btn--primary ml-btn--sm !min-h-9 !py-1 !px-3" @click="shout(s)"
              :aria-label="`${s.name} shouten`">SHOUT</button>
            <svg v-if="shouted === s.id" class="ml-megaphone" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor"
              stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m3 11 15-5v12L3 14v-3z" /><path d="M11.6 16.8a3 3 0 1 1-5.8-1.6" /><path d="M21 9.5v5" /></svg>
          </span>
        </li>
      </ul>
      <a v-if="soundHits.length > SOUNDS" href="#" class="mt-1 inline-block font-mono text-xs text-cyan underline underline-offset-4" @click="emit('close')">
        alle {{ soundHits.length }} Sounds in der Liste</a>
    </section>

    <!-- music -->
    <section v-if="partyEnabled" aria-label="Musik" data-testid="search-music">
      <p class="ml-label text-xs">MUSIK</p>
      <p v-if="q.length < 2" class="mt-1 font-mono text-xs text-ink-muted">// mindestens zwei Zeichen</p>
      <p v-else-if="musicError" class="mt-1 font-mono text-xs text-magenta">{{ musicError }}</p>
      <p v-else-if="loading && !music" class="mt-1 font-mono text-xs text-ink-muted">&gt; suche <span class="ml-cursor"></span></p>
      <template v-else-if="music">
        <div v-if="music.artists.length || music.albums.length" class="mt-2 flex gap-2 overflow-x-auto pb-1">
          <button v-for="ar in music.artists.slice(0, 3)" :key="ar.uri" type="button" @click="openInParty({ kind: 'artist', uri: ar.uri })"
            class="shrink-0 flex items-center gap-2 pe-3 rounded-full border-2 border-line-strong hover:border-cyan text-sm text-ink" :aria-label="`Künstler ${ar.name} öffnen`">
            <PartyCover :track="{ title: ar.name, artist: '', image_url: ar.image_url }" class="size-8 !rounded-full !border-0" />{{ ar.name }}</button>
          <button v-for="al in music.albums.slice(0, 3)" :key="al.uri" type="button" @click="openInParty({ kind: 'album', uri: al.uri })"
            class="shrink-0 flex items-center gap-2 pe-3 rounded-sm border-2 border-line-strong hover:border-cyan text-sm text-ink max-w-56" :aria-label="`Album ${al.name} öffnen`">
            <PartyCover :track="{ title: al.name, artist: al.artist, image_url: al.image_url }" class="size-8 !border-0" /><span class="truncate">{{ al.name }}</span></button>
        </div>
        <p v-if="!music.items.length" class="mt-1 font-mono text-xs text-ink-muted">// keine Songs gefunden</p>
        <ul class="mt-1 flex flex-col">
          <li v-for="s in music.items.slice(0, SONGS)" :key="s.uri" class="flex items-center gap-2 py-1 border-b border-line last:border-0">
            <PartyCover :track="s" class="size-9 shrink-0" />
            <div class="min-w-0 flex-1">
              <p class="truncate text-ink text-sm font-bold">{{ s.title }}</p>
              <p class="truncate text-xs text-ink-soft">{{ s.artist }} · {{ formatTime(s.duration_ms) }}</p>
            </div>
            <span v-if="queued.has(s.uri)" class="ml-tag ml-tag--cyan shrink-0">GEWÜNSCHT</span>
            <button v-else type="button" class="ml-btn ml-btn--primary ml-btn--sm !min-h-9 !py-1 !px-3 shrink-0" @click="wish(s)"
              :aria-label="`${s.title} wünschen`">+ Wünschen</button>
          </li>
        </ul>
        <button type="button" class="mt-1 font-mono text-xs text-cyan underline underline-offset-4" @click="openInParty({ query: q })">
          alle Musik-Ergebnisse in der Party</button>
      </template>
      <p v-if="notice" class="mt-2 ml-reward" role="status">{{ notice }}</p>
    </section>
  </div>
</template>
