<script setup>
// Easter egg: the networked jump'n'run "Treffpunkt" in an overlay. The game script is
// loaded only when the overlay opens (dynamic import), so the normal page stays light.
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import { sounds } from '../js/data.js'
import { favorites } from '../js/favorites.js'
import { ROOM, relayUrl, loadSoundsEnabled, saveSoundsEnabled, createSoundHook } from '../js/treff.js'
import { nick } from '../js/nick.js'
import { clearEggPending } from '../js/update.js'
import { createRunTracker } from '../js/leaderboard.js'
import LeaderboardView from './LeaderboardView.vue'

const emit = defineEmits(['close', 'nick'])

const host = ref(null)
const dialog = ref(null)
const loading = ref(true)
const failed = ref(false)
const players = ref(1)
const lastSound = ref('')
// points of the current run (only while playing yourself) go to the leaderboard
const tracker = createRunTracker('jumprun')
const runPoints = ref(0)
const soundsOn = ref(loadSoundsEnabled())

let game = null
let previousFocus = null

const soundHook = createSoundHook({
  getSounds: () => sounds.value,
  getFavorites: () => favorites.value,
  enabled: () => soundsOn.value,
})

function onPlayers(e) { players.value = e.detail.players }
function onSound(e) { lastSound.value = `${e.detail.player} ♪ ${e.detail.name}` }

function onScore(e) { tracker.add(e.detail); runPoints.value = tracker.points }
// game over (0 hearts): the run goes to the leaderboard
const runEnd = ref('')
async function onRunEnd() {
  const points = tracker.points
  runPoints.value = 0
  const entry = await tracker.end()
  runEnd.value = `Game Over: ${points} Punkte` + (entry ? ` · Bestwert ${entry.jumprun_best} · Platz ${entry.rank}` : '')
}
// the game takes the global nickname (restarts the game when it changes)
watch(nick, n => { if (game) game.setAttribute('name', n) })

function toggleSounds() {
  soundsOn.value = !soundsOn.value
  saveSoundsEnabled(soundsOn.value)
}

function onKey(e) {
  if (e.key === 'Escape') { e.preventDefault(); emit('close') }
}

onMounted(async () => {
  previousFocus = document.activeElement
  window.addEventListener('keydown', onKey)
  dialog.value?.focus()
  try {
    await import('../vendor/ml-games.js')
  } catch {
    failed.value = true
    loading.value = false
    return
  }
  clearEggPending() // loaded: no reload needed any more
  if (!host.value) return // closed while loading
  game = document.createElement('ml-game')
  game.setAttribute('game', 'treff')
  game.setAttribute('room', ROOM)
  game.setAttribute('server', relayUrl())
  game.setAttribute('name', nick.value)
  game.style.setProperty('--ml-game-radius', '12px')
  game.soundHook = soundHook
  game.addEventListener('ml-treff-players', onPlayers)
  game.addEventListener('ml-treff-sound', onSound)
  game.addEventListener('ml-score', onScore)
  game.addEventListener('ml-run-end', onRunEnd)
  host.value.appendChild(game)
  loading.value = false
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKey)
  if (game) { game.remove(); game = null } // closes the connection (says bye)
  tracker.end() // closing ends the run
  if (previousFocus && previousFocus.focus) previousFocus.focus()
})
</script>

<template>
  <div class="fixed inset-0 z-50 flex items-start md:items-center justify-center bg-void/85 overflow-y-auto p-3 md:p-8"
    @click.self="emit('close')">
    <div ref="dialog" role="dialog" aria-modal="true" aria-labelledby="treff-title" tabindex="-1"
      class="treff-egg w-full max-w-[960px] bg-panel border-2 border-malz rounded-md shadow-[6px_6px_0_var(--color-magenta-hot)] focus:outline-none">
      <div class="flex items-start justify-between gap-3 px-4 md:px-6 pt-4 md:pt-5">
        <div class="min-w-0">
          <p class="ml-label text-malz">// GEFUNDEN: EASTEREGG</p>
          <h2 id="treff-title" class="ml-display text-[22px] md:text-[32px] mt-1">Treff<span class="text-malz">punkt</span></h2>
          <p class="font-mono text-xs text-ink-muted mt-1">Jump'n'Run für alle im Soundshouter · Raum „{{ ROOM }}“</p>
        </div>
        <button type="button" @click="emit('close')" aria-label="Spiel schließen (Esc)"
          class="shrink-0 inline-flex items-center justify-center size-11 rounded-sm border-2 border-line-strong text-ink hover:border-cyan">
          <svg class="size-5" aria-hidden="true" viewBox="0 0 20 20" fill="none"><path stroke="currentColor" stroke-width="2" stroke-linecap="round" d="M4 4l12 12M16 4 4 16" /></svg>
        </button>
      </div>

      <div class="px-4 md:px-6 py-3 flex flex-wrap items-center gap-x-5 gap-y-2 font-mono text-sm">
        <span class="text-malz font-bold" data-testid="treff-players">Dabei: {{ players }}</span>
        <span class="text-ink-soft">Du: <button type="button" @click="emit('nick')" data-testid="treff-nick"
          class="text-cyan font-bold underline underline-offset-4">{{ nick }}</button></span>
        <span class="text-ink-soft" data-testid="treff-run">Lauf: <b class="text-malz">{{ runPoints }}</b></span>
        <span class="text-magenta" aria-live="polite" data-testid="treff-run-end">{{ runEnd }}</span>
        <button type="button" @click="toggleSounds" :aria-pressed="soundsOn ? 'true' : 'false'"
          class="h-9 px-3 rounded-full border-2 font-bold transition-colors"
          :class="soundsOn ? 'bg-tint-malz text-malz border-malz' : 'text-ink-muted border-line-strong hover:border-cyan'">
          Sounds im Spiel: {{ soundsOn ? 'an' : 'aus' }}
        </button>
        <span class="text-malz min-h-5" aria-live="polite" data-testid="treff-last-sound">{{ lastSound }}</span>
      </div>

      <div class="px-2 md:px-6 pb-4 md:pb-6">
        <p v-if="loading" class="px-4 py-10 font-mono text-sm text-ink-muted">&gt; lade spiel <span class="ml-cursor"></span></p>
        <p v-if="failed" class="px-4 py-10 font-mono text-sm text-magenta">Spiel konnte nicht geladen werden.</p>
        <div class="flex flex-col md:flex-row gap-4">
          <div ref="host" class="flex-1 min-w-0"></div>
          <aside class="md:w-44 shrink-0" aria-labelledby="treff-top">
            <p id="treff-top" class="ml-label mb-2">// TOP 5</p>
            <LeaderboardView compact :limit="5" />
          </aside>
        </div>
        <p class="font-mono text-xs text-ink-muted mt-2">
          Lautsprecher-Block anstoßen = Sound auf dem Server (Favoriten zuerst) · Bierkrug = 8 s Malzrausch · zwei im Rausch = PROST! · 3 Herzen: Geister und Abstürze kosten eins, bei Game Over zählen die Punkte des Laufs im Leaderboard
        </p>
      </div>
    </div>
  </div>
</template>
