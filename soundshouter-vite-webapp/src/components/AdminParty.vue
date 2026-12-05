<script setup>
// Admin > Party: state of the music service, its credentials (stored encrypted on the
// server, never shown again), the host's Spotify account and "save as playlist".
import { ref, reactive, computed, onMounted } from 'vue'
import axios from '../js/axios'
import { partyErrorText } from '../js/party.js'
import PartyCover from './PartyCover.vue'

const props = defineProps({
  // function returning the admin headers
  headers: { type: Function, required: true },
})

const LABELS = {
  soloist_api_key: 'Soloist-API-Key (spielt ab)',
  spotify_client_id: 'Client-ID der Spotify-App',
  spotify_client_secret: 'Client-Secret der Spotify-App',
  cider_app_token: 'App-Token aus Cider',
}
const SECRET = name => name !== 'spotify_client_id'

const state = ref(null)
const off = ref(false)
const error = ref('')
const message = ref('')
const inputs = reactive({})
const busy = ref(false)
const login = ref(null) // { authorize_url, redirect_uri }
const pasted = ref('')
const playlistName = ref(`LAN-Party ${new Date().toLocaleDateString('de-DE')}`)
const exported = ref(null)

const isSpotify = computed(() => state.value?.provider === 'spotify')

// short Soloist setup guide with a check per step
const setupSteps = computed(() => {
  const s = state.value
  if (!s || s.provider !== 'spotify') return []
  const stored = n => s.stored.includes(n)
  const player = s.player
  return [
    { done: !player || player.state !== 'missing', title: 'Soloist installieren',
      text: 'Spotify Premium nötig. Im Soloist-Dashboard die Linux-Version herunterladen und z. B. nach /usr/local/bin/soloist kopieren (chmod +x). Builds laufen nach 90 Tagen ab, dann die neue Version genauso ersetzen.',
      link: 'https://developer.spotify.com/dashboard/soloist' },
    { done: stored('soloist_api_key'), title: 'API-Key eintragen',
      text: 'Im selben Dashboard einen API-Key erzeugen und unten bei den Zugangsdaten als „Soloist-API-Key“ speichern. Der Soundshouter startet Soloist dann selbst.' },
    { done: s.status.connected, title: 'Soloist läuft',
      text: 'Wird automatisch erledigt. Hakt es, zeigt der Kasten „Player“ die Meldungen von Soloist. Läuft noch ein anderes Soloist im Terminal, das beenden.' },
    { done: s.status.ready, title: 'Gerät „Soundshouter“ auswählen',
      text: 'Einmalig in der Spotify-App (Handy oder Desktop, im selben Netz) beim Lautsprecher-Symbol das Gerät „Soundshouter“ wählen. Taucht es nicht auf: Firewall (Heimnetz freigeben) und auf dem Mac/iPhone „Lokales Netzwerk“ für Spotify erlauben.' },
    { done: s.status.search, title: 'Suche einrichten',
      text: 'Im Developer Dashboard eine App mit „Web API“ anlegen und Client-ID und Client-Secret unten eintragen.',
      link: 'https://developer.spotify.com/dashboard' },
    { done: s.account, optional: true, title: 'Spotify-Konto verbinden (optional)',
      text: 'Für „Als Playlist speichern“ und „Meine Playlists“ bei der Füllmusik: die angezeigte Redirect-URI in der App eintragen, dann unten „Spotify-Konto verbinden“.' },
  ]
})
const setupDone = computed(() => setupSteps.value.filter(s => !s.optional).every(s => s.done))

async function load() {
  try {
    state.value = (await axios.get('/api/v1/admin/party', { headers: props.headers() })).data
    threshold.value = state.value.downvote_threshold
    off.value = false
  } catch (err) {
    if (err?.response?.status === 404) off.value = true
    else error.value = partyErrorText(err)
  }
}

async function run(fn, done) {
  busy.value = true
  error.value = ''
  message.value = ''
  try {
    await fn()
    if (done) message.value = done
    await load()
  } catch (err) {
    error.value = partyErrorText(err)
  } finally {
    busy.value = false
  }
}

function save(name, value) {
  return run(async () => {
    await axios.put('/api/v1/admin/party/credentials', { [name]: value }, { headers: props.headers() })
    inputs[name] = ''
  }, value ? 'Gespeichert (verschlüsselt).' : 'Gelöscht.')
}

function startLogin() {
  return run(async () => {
    login.value = (await axios.post('/api/v1/admin/party/spotify/login', null, { headers: props.headers() })).data
    window.open(login.value.authorize_url, '_blank', 'noopener')
  })
}

function finishLogin() {
  return run(async () => {
    await axios.post('/api/v1/admin/party/spotify/callback', { url: pasted.value }, { headers: props.headers() })
    pasted.value = ''
    login.value = null
  }, 'Spotify-Konto verbunden.')
}

function logout() {
  return run(() => axios.delete('/api/v1/admin/party/spotify/account', { headers: props.headers() }), 'Konto getrennt.')
}

function exportPlaylist() {
  return run(async () => {
    exported.value = (await axios.post('/api/v1/admin/party/export', { name: playlistName.value }, { headers: props.headers() })).data
  })
}

function setStopped(stop) {
  return run(() => axios.post(`/api/v1/admin/party/${stop ? 'stop' : 'play'}`, null, { headers: props.headers() }),
    stop ? 'Musik gestoppt. Wünsche werden weiter gesammelt.' : 'Musik läuft wieder.')
}

function restartPlayer() {
  return run(() => axios.post('/api/v1/admin/party/player/restart', null, { headers: props.headers() }), 'Soloist wird neu gestartet.')
}

const PLAYER_STATES = { running: 'läuft', starting: 'startet', stopped: 'beendet', expired: 'abgelaufen', missing: 'nicht installiert', no_key: 'wartet auf API-Key' }

// fallback music: search, own playlists, or a pasted link
const plQuery = ref('')
const plResults = ref(null)
const plError = ref('')
async function findPlaylists(own = false) {
  plError.value = ''
  try {
    const q = own ? '' : plQuery.value.trim()
    plResults.value = (await axios.get(`/api/v1/admin/party/playlists${q ? `?q=${encodeURIComponent(q)}` : ''}`, { headers: props.headers() })).data
  } catch (err) {
    plResults.value = null
    plError.value = partyErrorText(err)
  }
}
function looksLikeLink(v) { return /^(spotify:|apple:|demo:|https?:\/\/)/.test(v.trim()) }
function chooseFallback(playlist) {
  return run(async () => {
    await axios.put('/api/v1/admin/party/fallback', { playlist }, { headers: props.headers() })
    plResults.value = null
    plQuery.value = ''
  }, playlist ? 'Füllmusik gesetzt. Sie läuft, solange niemand etwas wünscht.' : 'Keine Füllmusik mehr.')
}
function rememberPlaylist(playlist) {
  return run(() => axios.put('/api/v1/admin/party/fallback', { playlist, activate: false }, { headers: props.headers() }),
    'Playlist gemerkt.')
}
function forgetPlaylist(uri) {
  return run(() => axios.delete(`/api/v1/admin/party/playlists/saved?uri=${encodeURIComponent(uri)}`, { headers: props.headers() }),
    'Playlist entfernt.')
}
const isSaved = uri => (state.value?.saved_playlists || []).some(p => p.uri === uri)
const isActive = uri => state.value?.fallback_playlist?.uri === uri
// Spotify does not give out the names of its own mixes; they come once the playlist plays
const unnamed = pl => !pl.name || pl.name === pl.uri
const plName = pl => (unnamed(pl) ? 'Playlist ohne Titel' : pl.name)
function onPlaylistSubmit() {
  if (looksLikeLink(plQuery.value)) chooseFallback(plQuery.value.trim())
  else findPlaylists(false)
}

const threshold = ref(null)
function saveThreshold() {
  const t = Math.max(0, Math.min(100, Math.round(Number(threshold.value) || 0)))
  return run(() => axios.put('/api/v1/admin/party/settings', { downvote_threshold: t }, { headers: props.headers() }),
    t ? `Ab ${t} Gegenstimmen fliegt ein Song raus.` : 'Rausvoten ist aus.')
}

function setAutoplay(on) {
  return run(() => axios.put('/api/v1/admin/party/settings', { autoplay: on }, { headers: props.headers() }),
    on ? 'Ohne Wünsche spielt der Musikdienst Ähnliches weiter.' : 'Ohne Wünsche ist nach dem letzten Song Stille.')
}

function skip() {
  return run(() => axios.post('/api/v1/admin/party/skip', null, { headers: props.headers() }), 'Song wird übersprungen.')
}

function clearQueue() {
  if (!confirm('Alle offenen Wünsche löschen?')) return
  return run(() => axios.delete('/api/v1/admin/party/requests', { headers: props.headers() }), 'Warteschlange geleert.')
}

onMounted(load)
</script>

<template>
  <section class="mt-4 flex flex-col gap-4" data-testid="admin-party" aria-label="Party">
    <p v-if="off" class="text-ink-soft">
      Der Party-Modus ist aus. Zum Einschalten in der <code class="font-mono text-cyan">config.toml</code> eintragen und den Server neu starten:
      <code class="block mt-2 p-3 rounded-md bg-panel border-2 border-line font-mono text-sm whitespace-pre">[party]
enabled = true
provider = "spotify"   # oder "cider" oder "demo"</code>
    </p>
    <p v-else-if="!state && !error" class="font-mono text-sm text-ink-muted">&gt; lade <span class="ml-cursor"></span></p>

    <template v-if="state">
      <div class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4">
        <p class="font-mono text-sm text-ink-muted" data-testid="party-provider">
          &gt; {{ state.provider_label }}:
          <span :class="state.status.connected ? 'text-cyan' : 'text-magenta'">{{ state.status.connected ? 'verbunden' : 'nicht erreichbar' }}</span>
          · abspielen <span :class="state.status.ready ? 'text-cyan' : 'text-magenta'">{{ state.status.ready ? 'bereit' : 'nein' }}</span>
          · suche <span :class="state.status.search ? 'text-cyan' : 'text-magenta'">{{ state.status.search ? 'bereit' : 'nein' }}</span>
        </p>
        <p v-if="state.status.message" class="mt-2 text-sm text-ink-soft">{{ state.status.message }}</p>
        <p class="mt-2 font-mono text-xs text-ink-muted">
          max. {{ state.max_open_per_nick || '∞' }} offene Wünsche pro Nick
          · Füllmusik: {{ state.fallback_playlist ? plName(state.fallback_playlist) : 'keine' }}
        </p>
        <p v-if="state.stopped" class="mt-2 font-mono text-sm text-magenta" data-testid="party-stopped">❚❚ Musik gestoppt. Wünsche werden weiter gesammelt.</p>
        <div class="mt-3 flex flex-wrap gap-2">
          <button v-if="state.stopped" type="button" class="ml-btn ml-btn--primary ml-btn--sm" :disabled="busy" @click="setStopped(false)">▶ Musik starten</button>
          <button v-else type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="setStopped(true)">❚❚ Musik stoppen</button>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="skip">⏭ Song überspringen</button>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="clearQueue">Warteschlange leeren</button>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm ms-auto" :disabled="busy" @click="load">Neu laden</button>
        </div>
      </div>

      <!-- voting out -->
      <form class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4 flex flex-wrap items-end gap-3" data-testid="party-threshold"
        @submit.prevent="saveThreshold">
        <div class="flex-1 min-w-[14rem]">
          <label for="party-downvotes" class="font-bold text-ink">Rausvoten</label>
          <p class="text-sm text-ink-soft">Ab so vielen Gegenstimmen fliegt ein Song aus der Warteschlange. Ein laufender Song wird dann
            nach mindestens 2 Minuten ausgeblendet und der nächste startet. 0 = aus.</p>
        </div>
        <input id="party-downvotes" v-model="threshold" type="number" min="0" max="100" step="1"
          class="w-24 h-11 px-3 rounded-md bg-void border-2 border-line-strong text-ink focus:border-cyan focus:outline-none font-mono" />
        <button type="submit" class="ml-btn ml-btn--primary ml-btn--sm" :disabled="busy || threshold === state.downvote_threshold">Speichern</button>
      </form>

      <!-- Soloist setup guide (Spotify) -->
      <details v-if="setupSteps.length" :open="!setupDone" class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4" data-testid="party-setup">
        <summary class="cursor-pointer font-bold text-ink">
          Einrichtung Spotify <span class="font-mono text-sm" :class="setupDone ? 'text-cyan' : 'text-magenta'">
            ({{ setupSteps.filter(s => s.done).length }}/{{ setupSteps.length }})</span>
        </summary>
        <ol class="mt-3 flex flex-col gap-3">
          <li v-for="(step, i) in setupSteps" :key="i" class="flex gap-3" :data-done="step.done ? 'true' : 'false'">
            <span class="shrink-0 size-7 rounded-full border-2 flex items-center justify-center font-mono text-sm font-bold"
              :class="step.done ? 'bg-cyan border-cyan text-on-accent' : 'border-line-strong text-ink-muted'" aria-hidden="true">{{ step.done ? '✓' : i + 1 }}</span>
            <div class="min-w-0">
              <p class="font-bold" :class="step.done ? 'text-ink-soft' : 'text-ink'">{{ step.title }}<span class="sr-only">{{ step.done ? ' (erledigt)' : '' }}</span></p>
              <p class="text-sm text-ink-soft">{{ step.text }}
                <a v-if="step.link" :href="step.link" target="_blank" rel="noopener" class="text-cyan underline underline-offset-4">Öffnen</a></p>
            </div>
          </li>
        </ol>
      </details>

      <!-- fallback music -->
      <div class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4" data-testid="party-fallback">
        <h3 class="font-bold text-ink">Füllmusik</h3>
        <p class="text-sm text-ink-soft mt-1">Diese Playlist läuft, wenn niemand etwas wünscht. Ein Wunsch kommt beim nächsten Songwechsel dran.</p>
        <ul v-if="state.saved_playlists && state.saved_playlists.length" class="mt-3 flex flex-col gap-2" aria-label="Gemerkte Playlists" data-testid="saved-playlists">
          <li v-for="pl in state.saved_playlists" :key="pl.uri" class="flex items-center gap-3 rounded-md p-2 border-2"
            :class="isActive(pl.uri) ? 'border-magenta bg-tint-magenta' : 'border-line bg-void'" :data-active="isActive(pl.uri) ? 'true' : 'false'">
            <PartyCover :track="{ title: plName(pl), artist: pl.owner || '', image_url: pl.image_url }" class="size-11 shrink-0" />
            <div class="min-w-0 flex-1">
              <p class="font-bold text-ink truncate" :class="unnamed(pl) ? 'italic text-ink-soft' : ''">{{ plName(pl) }}</p>
              <p class="text-xs text-ink-soft truncate">
                <template v-if="unnamed(pl)">Titel kommt, sobald sie einmal läuft · </template>{{ pl.owner || '' }}<template v-if="pl.tracks"> · {{ pl.tracks }} Songs</template>
                <a v-if="pl.link" :href="pl.link" target="_blank" rel="noopener" class="text-cyan underline underline-offset-4 ms-1">öffnen</a></p>
            </div>
            <span v-if="isActive(pl.uri)" class="ml-tag ml-tag--magenta shrink-0">AKTIV</span>
            <button v-else type="button" class="ml-btn ml-btn--ghost ml-btn--sm shrink-0" :disabled="busy" @click="chooseFallback(pl.uri)"
              :aria-label="`${plName(pl)} als Füllmusik`">Auswählen</button>
            <button type="button" class="shrink-0 h-10 px-3 rounded-sm border-2 border-line-strong text-ink-soft hover:border-magenta text-xs"
              :disabled="busy" @click="forgetPlaylist(pl.uri)" :aria-label="`${plName(pl)} entfernen`">✕</button>
          </li>
        </ul>
        <p v-else class="mt-2 font-mono text-sm text-ink-muted" data-testid="fallback-current">&gt; noch keine Playlist</p>
        <button v-if="state.fallback_playlist" type="button" class="mt-2 ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="chooseFallback('')">
          Keine Füllmusik</button>
        <fieldset class="mt-3" :disabled="busy" data-testid="party-idle">
          <legend class="text-sm text-ink">Ohne Wünsche und ohne Füllmusik:</legend>
          <label class="mt-1 flex items-center gap-2 text-sm text-ink-soft">
            <input type="radio" name="party-idle" :checked="state.autoplay" @change="setAutoplay(true)" class="accent-[var(--color-magenta)]" />
            Der Musikdienst spielt Ähnliches weiter (Spotify-Autoplay)</label>
          <label class="mt-1 flex items-center gap-2 text-sm text-ink-soft">
            <input type="radio" name="party-idle" :checked="!state.autoplay" @change="setAutoplay(false)" class="accent-[var(--color-magenta)]" />
            Stille nach dem letzten Wunsch</label>
        </fieldset>
        <form class="mt-3 flex flex-wrap gap-2" @submit.prevent="onPlaylistSubmit">
          <label for="party-playlist-search" class="sr-only">Playlist suchen oder Link einfügen</label>
          <input id="party-playlist-search" v-model="plQuery" placeholder="Playlist suchen oder Link einfügen …" maxlength="200"
            class="flex-1 min-w-0 h-11 px-3 rounded-md bg-void border-2 border-line-strong text-ink focus:border-cyan focus:outline-none" />
          <button type="submit" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy || !plQuery.trim()">{{ looksLikeLink(plQuery) ? 'Übernehmen' : 'Suchen' }}</button>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="findPlaylists(true)">Meine Playlists</button>
        </form>
        <p v-if="plError" class="mt-2 font-mono text-sm text-magenta" role="alert">{{ plError }}</p>
        <p v-else-if="plResults && !plResults.length" class="mt-2 font-mono text-sm text-ink-muted">// keine Playlists gefunden</p>
        <ul v-if="plResults && plResults.length" class="mt-3 flex flex-col gap-2" aria-label="Playlists" data-testid="playlist-results">
          <li v-for="pl in plResults" :key="pl.uri" class="flex items-center gap-3 bg-void border-2 border-line rounded-md p-2">
            <PartyCover :track="{ title: pl.name, artist: pl.owner || '', image_url: pl.image_url }" class="size-11 shrink-0" />
            <div class="min-w-0 flex-1">
              <p class="font-bold text-ink truncate">{{ pl.name }}</p>
              <p class="text-xs text-ink-soft truncate">{{ pl.owner || '' }}<template v-if="pl.tracks"> · {{ pl.tracks }} Songs</template></p>
            </div>
            <span v-if="isSaved(pl.uri)" class="ml-tag ml-tag--cyan shrink-0">GEMERKT</span>
            <button v-else type="button" class="ml-btn ml-btn--ghost ml-btn--sm shrink-0" :disabled="busy" @click="rememberPlaylist(pl.uri)"
              :aria-label="`${pl.name} merken`">Merken</button>
            <button v-if="!isActive(pl.uri)" type="button" class="ml-btn ml-btn--primary ml-btn--sm shrink-0" :disabled="busy" @click="chooseFallback(pl.uri)"
              :aria-label="`${pl.name} abspielen`">Abspielen</button>
          </li>
        </ul>
      </div>

      <!-- the Soloist process soundshouter runs -->
      <div v-if="state.player" class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4" data-testid="party-player">
        <h3 class="font-bold text-ink">Player (Spotify Soloist)</h3>
        <p class="mt-1 font-mono text-sm text-ink-muted">
          &gt; soloist: <span :class="state.player.state === 'running' ? 'text-cyan' : 'text-magenta'">{{ PLAYER_STATES[state.player.state] || state.player.state }}</span>
        </p>
        <p class="mt-1 text-sm text-ink-soft">{{ state.player.message }}</p>
        <p v-if="state.player.state === 'running' && !state.status.ready" class="mt-2 text-sm text-ink">
          Einmalig nötig: In deiner Spotify-App (Handy oder Desktop) auf das Lautsprecher-Symbol tippen und das Gerät „Soundshouter“ auswählen.
          Damit meldet sich Soloist mit deinem Konto an; danach spielt der Soundshouter alles von selbst.
        </p>
        <div class="mt-3 flex flex-wrap items-start gap-2">
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="restartPlayer">Soloist neu starten</button>
          <details v-if="state.player.log.length" class="basis-full">
            <summary class="cursor-pointer text-sm text-ink-soft">Letzte Meldungen von Soloist</summary>
            <pre class="mt-2 p-3 rounded-md bg-void border-2 border-line font-mono text-xs text-ink-muted whitespace-pre-wrap max-h-60 overflow-auto">{{ state.player.log.join('\n') }}</pre>
          </details>
        </div>
      </div>

      <!-- credentials -->
      <div v-if="state.credentials.length" class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4">
        <h3 class="font-bold text-ink">Zugangsdaten</h3>
        <p class="text-sm text-ink-soft mt-1">
          Werden verschlüsselt gespeichert und nie wieder angezeigt. Keine Passwörter: nur Schlüssel, die du beim Dienst jederzeit widerrufen kannst.
          <template v-if="isSpotify"> Den Soloist-API-Key erzeugst du im
            <a class="text-cyan underline underline-offset-4" href="https://developer.spotify.com/dashboard/soloist" target="_blank" rel="noopener">Soloist-Dashboard</a>.
            Client-ID und Secret (für die Suche) bekommst du, wenn du im
            <a class="text-cyan underline underline-offset-4" href="https://developer.spotify.com/dashboard" target="_blank" rel="noopener">Spotify Developer Dashboard</a>
            eine eigene App anlegst (braucht Premium).</template>
        </p>
        <form v-for="name in state.credentials" :key="name" class="mt-3 flex flex-wrap items-center gap-2" @submit.prevent="save(name, inputs[name])">
          <label :for="`cred-${name}`" class="basis-full text-sm text-ink">
            {{ LABELS[name] || name }}
            <span v-if="state.stored.includes(name)" class="ml-2 ml-tag ml-tag--cyan">GESPEICHERT</span>
          </label>
          <input :id="`cred-${name}`" v-model="inputs[name]" :type="SECRET(name) ? 'password' : 'text'" autocomplete="off" spellcheck="false"
            :placeholder="state.stored.includes(name) ? 'neuen Wert eintragen' : ''"
            class="flex-1 min-w-0 h-11 px-3 rounded-md bg-void border-2 border-line-strong text-ink focus:border-cyan focus:outline-none font-mono text-sm" />
          <button type="submit" class="ml-btn ml-btn--primary ml-btn--sm" :disabled="busy || !inputs[name]">Speichern</button>
          <button v-if="state.stored.includes(name)" type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="save(name, '')">Löschen</button>
        </form>
      </div>

      <!-- Spotify account and playlist export -->
      <div v-if="isSpotify" class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4">
        <h3 class="font-bold text-ink">Party als Playlist speichern</h3>
        <p class="text-sm text-ink-soft mt-1">
          Dafür verbindest du einmal dein Spotify-Konto. Trag in deiner Spotify-App diese Redirect-URI ein:
          <code class="block mt-1 font-mono text-xs text-cyan break-all" data-testid="redirect-uri">{{ state.redirect_uri }}</code>
        </p>
        <template v-if="!state.account">
          <button type="button" class="mt-3 ml-btn ml-btn--primary ml-btn--sm" :disabled="busy" @click="startLogin">Spotify-Konto verbinden</button>
          <form v-if="login" class="mt-3 flex flex-col gap-2" @submit.prevent="finishLogin">
            <label for="party-callback" class="text-sm text-ink-soft">
              Nach dem Login landet der Browser auf einer 127.0.0.1-Adresse. Läuft Soundshouter nicht auf diesem Rechner, zeigt der Browser
              dort einen Fehler: dann die ganze Adresse aus der Adresszeile hier einfügen.
              <a class="text-cyan underline underline-offset-4" :href="login.authorize_url" target="_blank" rel="noopener">Login nochmal öffnen</a>
            </label>
            <input id="party-callback" v-model="pasted" type="url" placeholder="http://127.0.0.1:…?code=…&state=…"
              class="h-11 px-3 rounded-md bg-void border-2 border-line-strong text-ink focus:border-cyan focus:outline-none font-mono text-sm" />
            <button type="submit" class="self-start ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy || !pasted">Verbindung abschließen</button>
          </form>
        </template>
        <template v-else>
          <p class="mt-2 font-mono text-sm text-cyan">&gt; Konto verbunden</p>
          <form class="mt-3 flex flex-wrap gap-2" @submit.prevent="exportPlaylist">
            <label for="party-playlist" class="sr-only">Name der Playlist</label>
            <input id="party-playlist" v-model="playlistName" maxlength="100"
              class="flex-1 min-w-0 h-11 px-3 rounded-md bg-void border-2 border-line-strong text-ink focus:border-cyan focus:outline-none" />
            <button type="submit" class="ml-btn ml-btn--primary ml-btn--sm" :disabled="busy || !playlistName.trim()">Als Playlist speichern</button>
            <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="logout">Konto trennen</button>
          </form>
          <p v-if="exported" class="mt-2 ml-reward" role="status">
            {{ exported.tracks }} Songs gespeichert.
            <a v-if="exported.url" :href="exported.url" target="_blank" rel="noopener" class="underline underline-offset-4">Playlist öffnen</a>
          </p>
        </template>
      </div>
    </template>

    <p v-if="message" class="ml-reward" role="status">{{ message }}</p>
    <p v-if="error" class="font-mono text-sm text-magenta" role="alert">{{ error }}</p>
  </section>
</template>
