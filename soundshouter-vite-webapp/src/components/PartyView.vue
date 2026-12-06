<script setup>
// Party: what is playing, search the music service, request songs and vote for the
// requests of others. The server keeps the queue and plays the song with the most
// votes next; the live `party` event keeps this view current. Admins (secret from the
// admin view in this tab) can skip the song and remove requests.
import { ref, computed, watch, onMounted, onBeforeUnmount } from 'vue'
import axios from '../js/axios'
import { nick } from '../js/nick.js'
import { ADMIN_SECRET_KEY, ADMIN_HEADER } from '../js/admin.js'
import {
  fetchParty, searchSongs, requestSong, vote, downvote, progress, formatTime, partyErrorText,
  partyVersion, historyCsv, partyIntent,
} from '../js/party.js'
import PartyCover from './PartyCover.vue'
import PartySongRow from './PartySongRow.vue'

defineEmits(['nick'])

const state = ref(null)
const failed = ref(false)
const clock = ref(Date.now())
const query = ref('')
const results = ref([])
const artists = ref([])
const albums = ref([])
// artist/album pages the guest opened: [{ kind, uri, loading, error, data }]
const browseStack = ref([])
const browse = computed(() => browseStack.value[browseStack.value.length - 1] || null)
const nextOffset = ref(null)
const searching = ref(false)
const searchError = ref('')
const notice = ref(null) // { text, error }
const busy = ref(new Set())
const history = ref(null)
const adminSecret = ref('')
let clockTimer = null
let searchTimer = null
let noticeTimer = null
let searchSeq = 0

const now = computed(() => state.value?.now || null)
const track = computed(() => now.value?.track || null)
const position = computed(() => progress(now.value, clock.value))
const percent = computed(() => track.value?.duration_ms ? Math.min(100, 100 * position.value / track.value.duration_ms) : 0)
const queue = computed(() => state.value?.queue || [])
const queuedUris = computed(() => new Map(queue.value.map(e => [e.uri, e])))
const playingUri = computed(() => state.value?.playing?.uri)
const status = computed(() => now.value?.status || null)
const left = computed(() => {
  const max = state.value?.max_open_per_nick || 0
  return max ? Math.max(0, max - (state.value?.my_open || 0)) : null
})
const isMine = e => e.requested_by.toLowerCase() === nick.value.toLowerCase()

function say(text, error = false) {
  notice.value = { text, error }
  clearTimeout(noticeTimer)
  noticeTimer = setTimeout(() => { notice.value = null }, 4000)
}

async function load() {
  try {
    state.value = await fetchParty(axios, nick.value)
    failed.value = false
    if (history.value) loadHistory()
  } catch {
    failed.value = true
  }
}

let reloadTimer = null
function reloadSoon() {
  clearTimeout(reloadTimer)
  reloadTimer = setTimeout(load, 150)
}

async function runSearch(offset = 0) {
  const q = query.value.trim()
  browseStack.value = []
  if (!q) { results.value = []; artists.value = []; albums.value = []; nextOffset.value = null; searchError.value = ''; return }
  const seq = ++searchSeq
  searching.value = true
  searchError.value = ''
  try {
    const page = await searchSongs(axios, q, offset)
    if (seq !== searchSeq) return
    results.value = offset ? [...results.value, ...page.items] : page.items
    if (!offset) { artists.value = page.artists || []; albums.value = page.albums || [] }
    nextOffset.value = page.next ?? null
  } catch (err) {
    if (seq !== searchSeq) return
    searchError.value = partyErrorText(err)
  } finally {
    if (seq === searchSeq) searching.value = false
  }
}

let browseId = 0
async function open(kind, uri) {
  const entry = { id: ++browseId, kind, uri, loading: true, error: '', data: null }
  browseStack.value = [...browseStack.value, entry]
  try {
    const data = (await axios.get(`/api/v1/party/${kind}?uri=${encodeURIComponent(uri)}`)).data
    replaceTop(entry, { ...entry, loading: false, data })
  } catch (err) {
    replaceTop(entry, { ...entry, loading: false, error: partyErrorText(err) })
  }
}
function replaceTop(old, next) {
  browseStack.value = browseStack.value.map(e => (e.id === old.id ? next : e))
}
const openArtist = ar => open('artist', ar.uri)
const openAlbum = al => open('album', al.uri)
function back() { browseStack.value = browseStack.value.slice(0, -1) }

function onInput() {
  clearTimeout(searchTimer)
  searchTimer = setTimeout(() => runSearch(0), 350)
}

function mark(key, on) {
  const s = new Set(busy.value)
  on ? s.add(key) : s.delete(key)
  busy.value = s
}

async function wish(song) {
  const key = `w:${song.uri}`
  if (busy.value.has(key)) return
  mark(key, true)
  try {
    const r = await requestSong(axios, song.uri)
    say(r.duplicate ? `„${song.title}“ war schon gewünscht. Dein Vote zählt.` : `„${song.title}“ ist in der Warteschlange.`)
    await load()
  } catch (err) {
    say(partyErrorText(err), true)
  } finally {
    mark(key, false)
  }
}

async function toggleVote(e) {
  const key = `v:${e.id}`
  if (busy.value.has(key)) return
  mark(key, true)
  try {
    await vote(axios, e.id, !e.voted)
    await load()
  } catch (err) {
    say(partyErrorText(err), true)
  } finally {
    mark(key, false)
  }
}

// against a song: once more takes the downvote back
async function toggleDown(e) {
  const key = `v:${e.id}`
  if (busy.value.has(key)) return
  mark(key, true)
  try {
    if (e.downvoted) await vote(axios, e.id, false)
    else {
      const r = await downvote(axios, e.id)
      if (r.removed) say(`„${e.title}“ wurde rausgevotet.`)
      else if (state.value?.downvote_threshold && state.value.playing?.id === e.id) {
        say(`Dagegen gestimmt (${r.downvotes}/${state.value.downvote_threshold}).`)
      }
    }
    await load()
  } catch (err) {
    say(partyErrorText(err), true)
  } finally {
    mark(key, false)
  }
}

const adminHeaders = () => ({ [ADMIN_HEADER]: adminSecret.value })
async function setStopped(stop) {
  try { await axios.post(`/api/v1/admin/party/${stop ? 'stop' : 'play'}`, null, { headers: adminHeaders() }); await load() }
  catch (err) { say(partyErrorText(err), true) }
}
async function skip() {
  try { await axios.post('/api/v1/admin/party/skip', null, { headers: adminHeaders() }); say('Song wird übersprungen.') }
  catch (err) { say(partyErrorText(err), true) }
}
async function removeEntry(e) {
  try { await axios.delete(`/api/v1/admin/party/requests/${e.id}`, { headers: adminHeaders() }); await load() }
  catch (err) { say(partyErrorText(err), true) }
}

async function loadHistory() {
  try { history.value = (await axios.get('/api/v1/party/history')).data } catch { history.value = history.value || [] }
}
function toggleHistory(ev) {
  if (ev.target.open && !history.value) loadHistory()
}

function download() {
  const blob = new Blob(['﻿' + historyCsv(history.value || [])], { type: 'text/csv;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `party-${new Date().toISOString().slice(0, 10)}.csv`
  document.body.appendChild(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}

onMounted(() => {
  try { adminSecret.value = sessionStorage.getItem(ADMIN_SECRET_KEY) || '' } catch { /* none */ }
  load()
  clockTimer = setInterval(() => { clock.value = Date.now() }, 1000)
})
onBeforeUnmount(() => {
  clearInterval(clockTimer)
  clearTimeout(searchTimer)
  clearTimeout(noticeTimer)
  clearTimeout(reloadTimer)
})
watch(partyVersion, reloadSoon)

// the search at the top asked to open an artist/album or to search here
function takeIntent(intent) {
  if (!intent) return
  partyIntent.value = null
  if (intent.query) { query.value = intent.query; runSearch(0) }
  else { browseStack.value = []; open(intent.kind, intent.uri) }
}
watch(partyIntent, takeIntent)
onMounted(() => takeIntent(partyIntent.value))
watch(nick, load)
</script>

<template>
  <section class="px-4 md:px-8 py-6 md:py-10 max-w-[1100px]" aria-labelledby="party-title" data-testid="party">
    <p class="ml-label">03 // PARTY</p>
    <h1 id="party-title" class="ml-display text-[24px] sm:text-[32px] md:text-[40px] mt-1 md:mt-2">
      Was läuft als <span class="text-magenta">Nächstes</span>?
    </h1>
    <p class="text-sm text-ink-soft mt-2">
      Du wünschst als <button type="button" class="text-cyan underline underline-offset-4" @click="$emit('nick')">{{ nick }}</button>.
      <template v-if="left !== null"> Noch <b class="text-ink" data-testid="party-left">{{ left }}</b> {{ left === 1 ? 'Wunsch' : 'Wünsche' }} frei.</template>
      Die meisten Votes laufen zuerst<template v-if="state && state.downvote_threshold">, bei {{ state.downvote_threshold }} Gegenstimmen fliegt ein Song raus</template>.
    </p>

    <p v-if="failed" class="mt-6 font-mono text-sm text-magenta" role="alert">Die Party konnte nicht geladen werden.</p>
    <p v-else-if="!state" class="mt-6 font-mono text-sm text-ink-muted">&gt; lade party <span class="ml-cursor"></span></p>
    <template v-else>
      <p v-if="status && status.message" data-testid="party-status" role="status"
        class="mt-4 px-4 py-2 rounded-md border-2 font-mono text-sm"
        :class="status.ready ? 'border-line-strong text-ink-muted' : 'border-magenta text-ink'">
        {{ status.ready ? '//' : '!' }} {{ status.message }}
      </p>

      <!-- now playing -->
      <div class="mt-6 bg-panel border-2 border-line rounded-md md:rounded-lg p-4 md:p-5 flex gap-4 items-center" data-testid="party-now"
        :class="track && now.playing ? 'shadow-[4px_4px_0_var(--color-magenta-hot)]' : ''">
        <PartyCover :track="track" class="size-20 md:size-28 shrink-0" />
        <div class="min-w-0 flex-1">
          <p class="ml-label text-xs" data-testid="party-now-label">{{ state.stopped ? 'MUSIK GESTOPPT' : track ? (now.playing ? 'LÄUFT GERADE' : 'PAUSIERT') : 'STILLE' }}</p>
          <template v-if="track">
            <p class="font-bold text-lg md:text-xl text-ink truncate mt-1" data-testid="party-now-title">{{ track.title }}</p>
            <p class="text-sm text-ink-soft truncate">{{ track.artist }}<span v-if="track.album" class="text-ink-muted"> · {{ track.album }}</span></p>
            <p class="font-mono text-xs mt-1" :class="state.playing ? 'text-cyan' : 'text-ink-muted'">
              <template v-if="state.playing">gewünscht von {{ state.playing.requested_by }} · {{ state.playing.votes }} {{ state.playing.votes === 1 ? 'Vote' : 'Votes' }}<template v-if="state.playing.downvotes"> · {{ state.playing.downvotes }} dagegen</template></template>
              <template v-else>// läuft ohne Wunsch, danach kommt die Warteschlange</template>
            </p>
            <div class="mt-2 flex items-center gap-2 font-mono text-xs text-ink-muted">
              <span>{{ formatTime(position) }}</span>
              <div class="h-2 flex-1 rounded-full bg-line overflow-hidden" role="progressbar" aria-label="Fortschritt"
                :aria-valuenow="Math.round(percent)" aria-valuemin="0" aria-valuemax="100">
                <div class="h-full bg-magenta transition-[width] duration-1000 ease-linear" :style="{ width: percent + '%' }"></div>
              </div>
              <span>{{ formatTime(track.duration_ms) }}</span>
            </div>
          </template>
          <p v-else class="text-ink-soft mt-1">Gerade läuft nichts. Wünsch dir was!</p>
        </div>
        <button v-if="state.playing && state.downvote_threshold" type="button" @click="toggleDown(state.playing)"
          :disabled="busy.has(`v:${state.playing.id}`)" data-testid="party-now-down"
          :aria-pressed="state.playing.downvoted ? 'true' : 'false'"
          :aria-label="`Gegen ${state.playing.title} stimmen: ${state.playing.downvotes} von ${state.downvote_threshold}`"
          :title="`Bei ${state.downvote_threshold} Gegenstimmen wird der Song nach ${Math.round(state.min_play_secs / 60)} Minuten ausgeblendet.`"
          class="shrink-0 self-start min-w-14 h-12 px-2 rounded-sm border-2 font-mono font-bold flex flex-col items-center justify-center leading-none transition-colors"
          :class="state.playing.downvoted ? 'bg-cyan border-cyan text-on-accent' : 'border-line-strong text-ink-muted hover:border-cyan'">
          <span aria-hidden="true">▼</span><span class="text-xs">{{ state.playing.downvotes }}/{{ state.downvote_threshold }}</span>
        </button>
        <div v-if="adminSecret" class="flex flex-col gap-2 shrink-0 self-start">
          <button v-if="state.stopped" type="button" class="ml-btn ml-btn--primary ml-btn--sm" @click="setStopped(false)"
            aria-label="Musik starten">▶<span class="max-sm:hidden">Start</span></button>
          <button v-else type="button" class="ml-btn ml-btn--ghost ml-btn--sm" @click="setStopped(true)"
            aria-label="Musik stoppen">❚❚<span class="max-sm:hidden">Stopp</span></button>
          <button v-if="track" type="button" class="ml-btn ml-btn--ghost ml-btn--sm" @click="skip"
            aria-label="Song überspringen">⏭<span class="max-sm:hidden">Skip</span></button>
        </div>
      </div>

      <div class="mt-6 grid grid-cols-1 gap-6 lg:grid-cols-2 items-start">
        <!-- search -->
        <div class="min-w-0">
          <h2 class="font-bold text-ink text-lg">Song suchen</h2>
          <form class="mt-2 flex gap-2" role="search" @submit.prevent="runSearch(0)">
            <label for="party-search" class="sr-only">Song oder Interpret</label>
            <input id="party-search" v-model="query" @input="onInput" type="search" autocomplete="off" maxlength="100"
              placeholder="Song oder Interpret …"
              class="flex-1 min-w-0 h-12 px-4 rounded-md bg-panel border-2 border-line-strong text-ink placeholder:text-ink-muted focus:border-cyan focus:outline-none" />
            <button type="submit" class="ml-btn ml-btn--ghost ml-btn--sm h-12">Suchen</button>
          </form>
          <p v-if="searchError" class="mt-2 font-mono text-sm text-magenta" role="alert">{{ searchError }}</p>
          <p v-else-if="searching && !results.length" class="mt-3 font-mono text-sm text-ink-muted">&gt; suche <span class="ml-cursor"></span></p>
          <p v-else-if="query.trim() && !searching && !results.length" class="mt-3 font-mono text-sm text-ink-muted">// nichts gefunden</p>
          <!-- an artist or album the guest opened -->
          <div v-if="browse" class="mt-3" data-testid="party-browse">
            <button type="button" class="font-mono text-sm text-cyan underline underline-offset-4" @click="back">
              ← {{ browseStack.length > 1 ? 'zurück' : 'zur Suche' }}</button>
            <p v-if="browse.loading" class="mt-3 font-mono text-sm text-ink-muted">&gt; lade <span class="ml-cursor"></span></p>
            <p v-else-if="browse.error" class="mt-3 font-mono text-sm text-magenta" role="alert">{{ browse.error }}</p>
            <template v-else-if="browse.kind === 'album'">
              <div class="mt-3 flex items-center gap-3">
                <PartyCover :track="{ title: browse.data.album.name, artist: browse.data.album.artist, image_url: browse.data.album.image_url }" class="size-20 shrink-0" />
                <div class="min-w-0">
                  <p class="ml-label text-xs">ALBUM</p>
                  <h3 class="font-bold text-ink text-lg truncate" data-testid="browse-title">{{ browse.data.album.name }}</h3>
                  <p class="text-sm text-ink-soft truncate">{{ browse.data.album.artist }}<template v-if="browse.data.album.year"> · {{ browse.data.album.year }}</template></p>
                </div>
              </div>
              <ol class="mt-3 flex flex-col gap-2" aria-label="Songs des Albums">
                <PartySongRow v-for="(s, i) in browse.data.tracks" :key="s.uri" :song="s" :number="i + 1"
                  :queued="queuedUris.get(s.uri)" :playing="playingUri === s.uri"
                  :busy="busy.has(`w:${s.uri}`) || (queuedUris.has(s.uri) && busy.has(`v:${queuedUris.get(s.uri).id}`))"
                  @wish="wish" @vote="toggleVote" />
              </ol>
            </template>
            <template v-else-if="browse.kind === 'artist'">
              <div class="mt-3 flex items-center gap-3">
                <PartyCover :track="{ title: browse.data.artist.name, artist: '', image_url: browse.data.artist.image_url }" class="size-20 shrink-0 !rounded-full" />
                <div class="min-w-0">
                  <p class="ml-label text-xs">KÜNSTLER</p>
                  <h3 class="font-bold text-ink text-lg truncate" data-testid="browse-title">{{ browse.data.artist.name }}</h3>
                </div>
              </div>
              <template v-if="browse.data.albums.length">
                <h4 class="mt-4 font-bold text-ink">Alben</h4>
                <ul class="mt-2 grid grid-cols-2 sm:grid-cols-3 gap-2" aria-label="Alben">
                  <li v-for="al in browse.data.albums" :key="al.uri">
                    <button type="button" class="w-full text-left bg-panel border-2 border-line rounded-md p-2 hover:border-cyan" @click="openAlbum(al)">
                      <PartyCover :track="{ title: al.name, artist: al.artist, image_url: al.image_url }" class="w-full aspect-square" />
                      <p class="mt-1 font-bold text-sm text-ink truncate">{{ al.name }}</p>
                      <p class="text-xs text-ink-muted">{{ al.year || '' }}</p>
                    </button>
                  </li>
                </ul>
              </template>
              <h4 v-if="browse.data.tracks.length" class="mt-4 font-bold text-ink">Songs</h4>
              <ul class="mt-2 flex flex-col gap-2" aria-label="Songs">
                <PartySongRow v-for="s in browse.data.tracks" :key="s.uri" :song="s"
                  :queued="queuedUris.get(s.uri)" :playing="playingUri === s.uri"
                  :busy="busy.has(`w:${s.uri}`) || (queuedUris.has(s.uri) && busy.has(`v:${queuedUris.get(s.uri).id}`))"
                  @wish="wish" @vote="toggleVote" />
              </ul>
            </template>
          </div>

          <template v-else>
            <template v-if="artists.length">
              <h3 class="mt-4 font-mono text-xs text-ink-muted">KÜNSTLER</h3>
              <ul class="mt-2 flex gap-3 overflow-x-auto pb-1" aria-label="Künstler" data-testid="party-artists">
                <li v-for="ar in artists" :key="ar.uri" class="shrink-0">
                  <button type="button" class="w-24 flex flex-col items-center gap-1 text-center group" @click="openArtist(ar)" :aria-label="`Künstler ${ar.name} öffnen`">
                    <PartyCover :track="{ title: ar.name, artist: '', image_url: ar.image_url }" class="size-20 !rounded-full border-2 group-hover:border-cyan" />
                    <span class="text-xs text-ink w-full truncate">{{ ar.name }}</span>
                  </button>
                </li>
              </ul>
            </template>
            <template v-if="albums.length">
              <h3 class="mt-4 font-mono text-xs text-ink-muted">ALBEN</h3>
              <ul class="mt-2 flex gap-3 overflow-x-auto pb-1" aria-label="Alben" data-testid="party-albums">
                <li v-for="al in albums" :key="al.uri" class="shrink-0">
                  <button type="button" class="w-28 text-left group" @click="openAlbum(al)" :aria-label="`Album ${al.name} öffnen`">
                    <PartyCover :track="{ title: al.name, artist: al.artist, image_url: al.image_url }" class="size-28 group-hover:border-cyan" />
                    <p class="mt-1 text-xs font-bold text-ink truncate">{{ al.name }}</p>
                    <p class="text-xs text-ink-muted truncate">{{ al.artist }}</p>
                  </button>
                </li>
              </ul>
            </template>
            <h3 v-if="results.length && (artists.length || albums.length)" class="mt-4 font-mono text-xs text-ink-muted">SONGS</h3>
            <ul class="mt-3 flex flex-col gap-2" aria-label="Suchergebnisse" data-testid="party-results">
              <PartySongRow v-for="s in results" :key="s.uri" :song="s"
                :queued="queuedUris.get(s.uri)" :playing="playingUri === s.uri"
                :busy="busy.has(`w:${s.uri}`) || (queuedUris.has(s.uri) && busy.has(`v:${queuedUris.get(s.uri).id}`))"
                @wish="wish" @vote="toggleVote" />
            </ul>
            <button v-if="nextOffset !== null && results.length" type="button" class="mt-3 ml-btn ml-btn--ghost ml-btn--sm"
              :disabled="searching" @click="runSearch(nextOffset)">Mehr laden</button>
          </template>
        </div>

        <!-- queue -->
        <div class="min-w-0">
          <h2 class="font-bold text-ink text-lg">Warteschlange <span class="font-mono text-sm text-ink-muted">({{ queue.length }})</span></h2>
          <p v-if="!queue.length" class="mt-3 font-mono text-sm text-ink-muted">// noch leer. Wünsch dir was!</p>
          <ol class="mt-2 flex flex-col gap-2" aria-label="Warteschlange" data-testid="party-queue">
            <li v-for="(e, i) in queue" :key="e.id" :data-entry="e.title"
              class="flex items-center gap-3 bg-panel border-2 rounded-md p-2"
              :class="isMine(e) ? 'border-cyan bg-tint-cyan' : 'border-line'">
              <span class="w-6 text-right font-mono text-sm" :class="i === 0 ? 'text-malz font-bold' : 'text-ink-muted'">{{ i + 1 }}</span>
              <PartyCover :track="e" class="size-12 shrink-0" />
              <div class="min-w-0 flex-1">
                <p class="font-bold text-ink truncate">{{ e.title }}</p>
                <p class="text-xs text-ink-soft truncate">{{ e.artist }}</p>
                <p class="font-mono text-xs text-ink-muted truncate">von {{ e.requested_by }}<span v-if="isMine(e)" class="ml-2 ml-tag ml-tag--cyan">DEIN WUNSCH</span></p>
              </div>
              <button type="button" @click="toggleVote(e)" :disabled="busy.has(`v:${e.id}`)"
                :aria-pressed="e.voted ? 'true' : 'false'" :aria-label="`${e.title}: ${e.votes} Votes, ${e.voted ? 'Vote zurücknehmen' : 'voten'}`"
                class="shrink-0 min-w-14 h-12 px-2 rounded-sm border-2 font-mono font-bold flex flex-col items-center justify-center leading-none transition-colors"
                :class="e.voted ? 'bg-magenta border-magenta text-on-accent' : 'border-line-strong text-ink hover:border-cyan'">
                <span aria-hidden="true">▲</span><span>{{ e.votes }}</span>
              </button>
              <button type="button" @click="toggleDown(e)" :disabled="busy.has(`v:${e.id}`)"
                :aria-pressed="e.downvoted ? 'true' : 'false'" :aria-label="`${e.title}: ${e.downvotes} dagegen, ${e.downvoted ? 'zurücknehmen' : 'dagegen stimmen'}`"
                class="shrink-0 min-w-11 h-12 px-2 rounded-sm border-2 font-mono font-bold flex flex-col items-center justify-center leading-none transition-colors"
                :class="e.downvoted ? 'bg-cyan border-cyan text-on-accent' : 'border-line-strong text-ink-muted hover:border-cyan'">
                <span aria-hidden="true">▼</span><span>{{ e.downvotes }}</span>
              </button>
              <button v-if="adminSecret" type="button" @click="removeEntry(e)" :aria-label="`${e.title} entfernen`"
                class="shrink-0 h-12 px-3 rounded-sm border-2 border-line-strong text-ink-soft hover:border-magenta text-xs">✕</button>
            </li>
          </ol>

          <details class="mt-6" @toggle="toggleHistory">
            <summary class="cursor-pointer font-bold text-ink">Schon gelaufen</summary>
            <p v-if="history && !history.length" class="mt-2 font-mono text-sm text-ink-muted">// noch nichts</p>
            <ol v-else-if="history" class="mt-2 flex flex-col gap-1 text-sm" aria-label="Schon gelaufen">
              <li v-for="h in [...history].reverse()" :key="h.id" class="text-ink-soft truncate">
                <span class="text-ink">{{ h.title }}</span> · {{ h.artist }} <span class="font-mono text-xs text-ink-muted">({{ h.requested_by }})</span>
              </li>
            </ol>
            <button v-if="history && history.length" type="button" class="mt-3 ml-btn ml-btn--ghost ml-btn--sm" @click="download">
              Liste herunterladen (CSV)</button>
          </details>
        </div>
      </div>
    </template>

    <p v-if="notice" :key="notice.text" role="status" data-testid="party-notice"
      class="fixed left-3 right-3 md:left-auto md:right-8 bottom-24 z-40 px-4 py-3 rounded-md font-mono text-sm font-bold md:max-w-md"
      :class="notice.error ? 'bg-panel border-2 border-magenta text-ink' : 'bg-malz text-on-accent shadow-[4px_4px_0_var(--color-on-accent)]'">
      {{ notice.text }}</p>
  </section>
</template>
