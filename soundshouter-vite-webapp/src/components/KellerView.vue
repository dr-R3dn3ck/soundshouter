<script setup>
// "Kellerkind" from the megalaessig arcade as its own view (#keller), single player.
// The game script is loaded only here (shared chunk with the jump'n'run easter egg).
import { ref, onMounted, onBeforeUnmount } from 'vue'
import { nick } from '../js/nick.js'
import { createRunTracker } from '../js/leaderboard.js'

defineEmits(['nick'])

const host = ref(null)
const loading = ref(true)
const failed = ref(false)
const lastRun = ref(null)
let game = null
const tracker = createRunTracker('keller')

async function onRunEnd(e) {
  const entry = await tracker.end(e.detail.points)
  lastRun.value = { points: e.detail.points, entry }
}

onMounted(async () => {
  try {
    await import('../vendor/ml-games.js')
  } catch {
    failed.value = true
    loading.value = false
    return
  }
  if (!host.value) return
  game = document.createElement('ml-game')
  game.setAttribute('game', 'keller')
  game.setAttribute('mode', 'play')
  game.style.setProperty('--ml-game-radius', '12px')
  game.addEventListener('ml-run-end', onRunEnd)
  host.value.appendChild(game)
  loading.value = false
})

onBeforeUnmount(() => {
  if (game) { game.remove(); game = null }
})
</script>

<template>
  <section class="px-4 md:px-8 py-6 md:py-10 max-w-[1100px]" aria-labelledby="keller-title">
    <p class="ml-label">06 // SPIEL</p>
    <h1 id="keller-title" class="ml-display text-[24px] sm:text-[32px] md:text-[40px] mt-1 md:mt-2">Keller<span class="text-magenta">kind</span></h1>
    <p class="text-sm text-ink-soft mt-2 max-w-[65ch]">
      Räume voller Bugs, die Türen gehen erst auf, wenn der Raum leer ist. Am Ende wartet der Endgegner, dann geht es ein Stockwerk tiefer.
      WASD laufen, mit der Maus zielen und klicken (gedrückt halten = Dauerfeuer), Pfeiltasten schießen auch. Am Handy: gedrückt halten = hinlaufen, gezielt wird von selbst.
    </p>
    <p class="font-mono text-xs md:text-sm text-ink-muted mt-2">
      Du spielst als <button type="button" class="text-cyan underline underline-offset-4" @click="$emit('nick')">{{ nick }}</button> · Punkte eines Laufs zählen im Leaderboard
    </p>
    <p v-if="lastRun" class="font-mono text-sm mt-2" aria-live="polite" data-testid="keller-last-run">
      <span class="text-malz font-bold">Lauf vorbei: {{ lastRun.points }} Punkte</span>
      <span v-if="lastRun.entry" class="text-ink-soft"> · Bestwert {{ lastRun.entry.keller_best }} · Platz {{ lastRun.entry.rank }}</span>
    </p>
    <div class="mt-4">
      <p v-if="loading" class="py-10 font-mono text-sm text-ink-muted">&gt; lade spiel <span class="ml-cursor"></span></p>
      <p v-if="failed" class="py-10 font-mono text-sm text-magenta">Spiel konnte nicht geladen werden.</p>
      <div ref="host" data-testid="keller-host"></div>
    </div>
  </section>
</template>
