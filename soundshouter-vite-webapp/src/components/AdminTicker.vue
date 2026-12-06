<script setup>
// Admin: the fixed texts of the ticker at the top, one per line. Saved texts show up in
// every browser at once; an empty field restores the defaults.
import { ref, onMounted } from 'vue'
import axios from '../js/axios'
import { tickerLines, setTickerLines, TICKER_FILLER } from '../js/live.js'

const props = defineProps({
  // function returning the admin headers
  headers: { type: Function, required: true },
})

const MAX_LINES = 10
const MAX_LEN = 80
const text = ref('')
const busy = ref(false)
const message = ref('')
const error = ref('')

onMounted(() => { text.value = tickerLines.value.join('\n') })

async function save(lines) {
  busy.value = true
  error.value = ''
  message.value = ''
  try {
    const { data } = await axios.put('/api/v1/admin/ticker', { lines }, { headers: props.headers() })
    setTickerLines(data.lines)
    text.value = data.lines.join('\n')
    message.value = 'Gespeichert. Die Laufschrift ist in allen Browsern geändert.'
  } catch (err) {
    error.value = err?.response?.data?.message || 'Speichern hat nicht geklappt.'
  } finally {
    busy.value = false
  }
}

const lines = () => text.value.split('\n').map(l => l.trim()).filter(Boolean)
</script>

<template>
  <section class="mt-4 bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-4" aria-label="Laufschrift" data-testid="admin-ticker">
    <p class="font-mono text-sm text-ink-muted">&gt; laufschrift</p>
    <form class="mt-2 flex flex-col gap-2" @submit.prevent="save(lines())">
      <label for="ticker-lines" class="text-sm text-ink-soft">
        Die festen Texte oben in der Laufschrift, einer pro Zeile (höchstens {{ MAX_LINES }}, je {{ MAX_LEN }} Zeichen).
        Live-Shouts laufen weiterhin darüber.</label>
      <textarea id="ticker-lines" v-model="text" rows="4" spellcheck="false"
        class="w-full px-3 py-2 rounded-md bg-void border-2 border-line-strong text-ink font-mono text-sm focus:border-cyan focus:outline-none"></textarea>
      <div class="flex flex-wrap gap-2">
        <button type="submit" class="ml-btn ml-btn--primary ml-btn--sm" :disabled="busy">Speichern</button>
        <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" :disabled="busy" @click="save([])"
          :title="TICKER_FILLER.join(' · ')">Standardtexte</button>
      </div>
    </form>
    <p v-if="message" class="mt-2 ml-reward" role="status">{{ message }}</p>
    <p v-if="error" class="mt-2 font-mono text-sm text-magenta" role="alert">{{ error }}</p>
  </section>
</template>
