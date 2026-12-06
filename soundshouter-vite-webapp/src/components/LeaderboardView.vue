<script setup>
// Leaderboard: highscore = Jump'n'Run best + Kellerkind best + weight × shouts.
// Updates itself after own game results and live SHOUT events. Admins (secret from
// the admin view in this tab) can delete entries or reset the board.
import { ref, computed, watch, onMounted } from 'vue'
import axios from '../js/axios'
import { nick } from '../js/nick.js'
import { ADMIN_SECRET_KEY } from '../js/admin.js'
import { fetchBoard, boardVersion } from '../js/leaderboard.js'

const props = defineProps({
  limit: { type: Number, default: 50 },
  compact: { type: Boolean, default: false }, // top list in the game overlay
})
defineEmits(['nick'])

const board = ref(null)
const failed = ref(false)
const adminSecret = ref('')
const isMe = e => e.nick.toLowerCase() === nick.value.toLowerCase()
const meOutside = computed(() => board.value && board.value.me && !board.value.entries.some(isMe))

async function load() {
  try {
    board.value = await fetchBoard(props.limit)
    failed.value = false
  } catch {
    failed.value = true
  }
}

async function remove(entry) {
  if (!confirm(`Eintrag „${entry.nick}“ löschen?`)) return
  await axios.delete(`/api/v1/admin/leaderboard/${encodeURIComponent(entry.nick)}`, { headers: { 'X-Admin-Secret': adminSecret.value } })
  load()
}
async function resetAll() {
  if (!confirm('Leaderboard komplett zurücksetzen?')) return
  await axios.delete('/api/v1/admin/leaderboard', { headers: { 'X-Admin-Secret': adminSecret.value } })
  load()
}

onMounted(() => {
  if (!props.compact) {
    try { adminSecret.value = sessionStorage.getItem(ADMIN_SECRET_KEY) || '' } catch { /* none */ }
  }
  load()
})
watch([boardVersion, nick], load)
</script>

<template>
  <!-- compact: top list in the game overlay -->
  <ol v-if="compact" class="font-mono text-xs flex flex-col gap-1" aria-label="Top 5">
    <li v-for="e in (board ? board.entries : [])" :key="e.nick" class="flex gap-2"
      :class="e.rank === 1 ? 'text-malz font-bold' : isMe(e) ? 'text-cyan' : 'text-ink-soft'">
      <span class="w-5 text-right">{{ e.rank }}.</span><span class="flex-1 truncate">{{ e.nick }}</span><span>{{ e.score }}</span>
    </li>
    <li v-if="board && !board.entries.length" class="text-ink-muted">// noch leer</li>
  </ol>

  <section v-else class="px-4 md:px-8 py-6 md:py-10 max-w-[1100px]" aria-labelledby="board-title">
    <p class="ml-label">03 // LEADERBOARD</p>
    <h1 id="board-title" class="ml-display text-[24px] sm:text-[32px] md:text-[40px] mt-1 md:mt-2">Wer ist am <span class="text-magenta">lautesten</span>?</h1>
    <p class="font-mono text-xs md:text-sm text-ink-muted mt-2" v-if="board">
      Highscore = Jump'n'Run-Bestwert + Kellerkind-Bestwert + {{ board.shout_weight }} × Shouts
    </p>
    <p class="text-sm text-ink-soft mt-2">
      Du spielst als <button type="button" class="text-cyan underline underline-offset-4" @click="$emit('nick')">{{ nick }}</button>.
    </p>

    <p v-if="failed" class="mt-6 font-mono text-sm text-magenta">Leaderboard konnte nicht geladen werden.</p>
    <p v-else-if="!board" class="mt-6 font-mono text-sm text-ink-muted">&gt; lade leaderboard <span class="ml-cursor"></span></p>
    <p v-else-if="!board.entries.length" class="mt-6 font-mono text-sm text-ink-muted">// noch niemand drin. Ein SHOUT reicht für den ersten Platz.</p>

    <div v-else class="mt-6 overflow-x-auto bg-panel border-2 border-line rounded-md">
      <table class="w-full text-left text-sm">
        <thead class="font-mono text-xs text-ink-muted border-b-2 border-line">
          <tr>
            <th scope="col" class="px-3 md:px-4 py-3 w-12">#</th>
            <th scope="col" class="px-3 md:px-4 py-3">Nick</th>
            <th scope="col" class="px-3 md:px-4 py-3 text-right">Shouts</th>
            <th scope="col" class="px-3 md:px-4 py-3 text-right max-sm:hidden">Jump'n'Run</th>
            <th scope="col" class="px-3 md:px-4 py-3 text-right max-sm:hidden">Kellerkind</th>
            <th scope="col" class="px-3 md:px-4 py-3 text-right">Highscore</th>
            <th v-if="adminSecret" scope="col" class="px-3 py-3"><span class="sr-only">Admin</span></th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="e in [...board.entries, ...(meOutside ? [board.me] : [])]" :key="e.nick"
            :data-me="isMe(e) ? 'true' : undefined"
            class="border-b border-line last:border-0"
            :class="[isMe(e) ? 'bg-tint-cyan' : '', e.rank === 1 ? 'text-malz' : '']">
            <td class="px-3 md:px-4 py-3 font-mono" :class="e.rank === 1 ? 'font-bold' : 'text-ink-muted'">{{ e.rank }}</td>
            <th scope="row" class="px-3 md:px-4 py-3 font-bold" :class="e.rank === 1 ? 'text-malz' : 'text-ink'">
              {{ e.nick }}<span v-if="isMe(e)" class="ml-2 ml-tag ml-tag--cyan">DU</span>
            </th>
            <td class="px-3 md:px-4 py-3 text-right font-mono">{{ e.shouts }}</td>
            <td class="px-3 md:px-4 py-3 text-right font-mono max-sm:hidden">{{ e.jumprun_best }}</td>
            <td class="px-3 md:px-4 py-3 text-right font-mono max-sm:hidden">{{ e.keller_best }}</td>
            <td class="px-3 md:px-4 py-3 text-right font-mono font-bold">{{ e.score }}</td>
            <td v-if="adminSecret" class="px-3 py-2 text-right">
              <button type="button" @click="remove(e)" :aria-label="`Eintrag ${e.nick} löschen`"
                class="h-9 px-3 rounded-sm border-2 border-line-strong text-ink-soft hover:border-magenta text-xs">löschen</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <button v-if="adminSecret && board && board.entries.length" type="button" @click="resetAll"
      class="mt-4 h-10 px-4 rounded-md border-2 border-magenta text-magenta text-sm hover:bg-magenta hover:text-on-accent">
      Admin: Leaderboard zurücksetzen
    </button>
  </section>
</template>
