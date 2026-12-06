<script setup>
// Dialog to change the global nickname.
import { ref, computed, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { nick, setNick, isValidNick, MAX_NICK } from '../js/nick.js'

const emit = defineEmits(['close'])
const value = ref(nick.value)
const input = ref(null)
const touched = ref(false)
const valid = computed(() => isValidNick(value.value))
let previousFocus = null

function save() {
  touched.value = true
  if (setNick(value.value)) emit('close')
}
function onKey(e) { if (e.key === 'Escape') { e.preventDefault(); emit('close') } }

onMounted(async () => {
  previousFocus = document.activeElement
  window.addEventListener('keydown', onKey)
  await nextTick()
  input.value?.focus()
  input.value?.select()
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKey)
  if (previousFocus && previousFocus.focus) previousFocus.focus()
})
</script>

<template>
  <div class="fixed inset-0 z-[60] flex items-start md:items-center justify-center bg-void/85 p-3 pt-20 md:p-8" @click.self="emit('close')">
    <form role="dialog" aria-modal="true" aria-labelledby="nick-title" @submit.prevent="save"
      class="w-full max-w-md bg-panel border-2 border-line-strong rounded-md shadow-[6px_6px_0_var(--color-magenta-hot)] p-5 flex flex-col gap-3">
      <p class="ml-label">// DEIN NICKNAME</p>
      <h2 id="nick-title" class="ml-display text-[22px]">Wer <span class="text-magenta">shoutet</span> hier?</h2>
      <p class="text-sm text-ink-soft">Gilt in der ganzen App: SHOUTs, Uploads, Spiele, Leaderboard und Live-Ticker. Gespeichert nur in diesem Browser.</p>
      <label for="nick-input" class="font-mono text-xs text-ink-muted">NICKNAME</label>
      <input id="nick-input" ref="input" v-model="value" :maxlength="MAX_NICK" autocomplete="nickname"
        :aria-invalid="touched && !valid ? 'true' : 'false'" aria-describedby="nick-hint"
        class="h-12 px-3 font-sans text-[15px] text-ink bg-void border-2 rounded-md focus:outline-none"
        :class="touched && !valid ? 'border-magenta' : 'border-line focus:border-cyan'" />
      <p id="nick-hint" class="font-mono text-xs" :class="touched && !valid ? 'text-magenta' : 'text-ink-muted'">
        1–{{ MAX_NICK }} Zeichen: Buchstaben, Zahlen, Leerzeichen, . _ -
      </p>
      <div class="flex gap-2 justify-end mt-1">
        <button type="button" @click="emit('close')"
          class="h-11 px-4 rounded-md border-2 border-line-strong text-ink hover:border-cyan">Abbrechen</button>
        <button type="submit"
          class="h-11 px-4 rounded-md bg-magenta text-on-accent font-bold hover:shadow-[3px_3px_0_var(--color-cyan)]">Speichern</button>
      </div>
    </form>
  </div>
</template>
