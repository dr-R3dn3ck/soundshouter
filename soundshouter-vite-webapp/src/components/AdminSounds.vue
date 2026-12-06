<script setup>
// Admin: all approved/imported sounds. Search, category filter, pages; withdraw /
// restore, delete for good, and trim afterwards (same waveform editor as the upload),
// with name/category corrections and "restore original".
import { ref, reactive, computed, watch, onMounted, onBeforeUnmount } from 'vue'
import axios from '../js/axios'
import UploadItem from './UploadItem.vue'
import CategoryCombo from './CategoryCombo.vue'
import { categoryOptions, subcategoryOptions } from '../js/combo.js'
import { encodeWav } from '../js/wav.js'

const props = defineProps({
  headers: { type: Function, required: true },
  categories: { type: Array, default: () => [] },
  subcategories: { type: Array, default: () => [] },
  pageSize: { type: Number, default: 25 },
  // injectable for tests; the browser's decoder by default
  decode: { type: Function, default: null },
})
const emit = defineEmits(['changed'])

const q = ref('')
const category = ref('')
const page = ref(0)
const data = ref({ total: 0, items: [] })
const loading = ref(false)
const notice = ref('')
const error = ref('')
const editing = ref(null) // {sound, item, saving, error}
// several sounds at once: category for the selection
const selected = ref([])
const bulkCat = ref('')
const bulkSub = ref('')
const catOptions = computed(() => categoryOptions(props.categories))
const subOptions = computed(() => subcategoryOptions(props.categories, props.subcategories, bulkCat.value))
async function applyBulk() {
  const changes = { category: bulkCat.value.trim(), subcategory: bulkSub.value.trim() }
  try {
    for (const id of selected.value) await axios.patch(`/api/v1/admin/sounds/${id}`, changes, { headers: props.headers() })
    notice.value = `${selected.value.length} Sounds jetzt in „${changes.category}${changes.subcategory ? ' > ' + changes.subcategory : ''}“.`
    selected.value = []
    emit('changed')
    load()
  } catch (err) {
    error.value = err?.response?.data?.error || 'Das hat nicht geklappt.'
  }
}

const pages = computed(() => Math.max(1, Math.ceil(data.value.total / props.pageSize)))
const catName = id => (props.categories.find(c => c.id === id) || {}).name || '—'
const subName = id => (props.subcategories.find(s => s.id === id) || {}).name || ''
const fmt = s => (Math.round(s * 100) / 100).toFixed(2)

async function load() {
  loading.value = true
  error.value = ''
  const params = new URLSearchParams({ limit: props.pageSize, skip: page.value * props.pageSize })
  if (q.value.trim()) params.set('q', q.value.trim())
  if (category.value) params.set('category', category.value)
  try {
    const { data: d } = await axios.get(`/api/v1/admin/sounds?${params}`, { headers: props.headers() })
    data.value = d
  } catch {
    error.value = 'Sounds konnten nicht geladen werden.'
  } finally {
    loading.value = false
  }
}
let searchTimer = null
watch(q, () => { clearTimeout(searchTimer); searchTimer = setTimeout(() => { page.value = 0; load() }, 250) })
watch(category, () => { page.value = 0; load() })
watch(page, load)
onMounted(load)
onBeforeUnmount(() => clearTimeout(searchTimer))

async function act(s, what) {
  const url = what === 'delete' ? `/api/v1/admin/sounds/${s.id}` : `/api/v1/admin/sounds/${s.id}/${what}`
  if (what === 'delete' && !confirm(`„${s.name}“ endgültig löschen? Datei und Play-Count sind dann weg.`)) return
  try {
    if (what === 'delete') await axios.delete(url, { headers: props.headers() })
    else await axios.post(url, null, { headers: props.headers() })
    notice.value = { hide: `„${s.name}“ ist zurückgezogen.`, show: `„${s.name}“ ist wieder da.`, delete: `„${s.name}“ ist gelöscht.`, restore: `„${s.name}“: Original wiederhergestellt.` }[what]
    emit('changed')
    load()
  } catch {
    error.value = 'Das hat nicht geklappt.'
  }
}

async function decodeBlob(blob) {
  if (props.decode) return props.decode(blob)
  const ctx = new (window.OfflineAudioContext || window.webkitOfflineAudioContext)(1, 1, 44100)
  return ctx.decodeAudioData(await blob.arrayBuffer())
}

async function edit(s) {
  const item = reactive({
    key: 'edit-' + s.id, fileName: s.name, name: s.name, buffer: null, start: 0, end: 0, status: 'new', message: '', error: '',
    category: catName(s.category_id) === '—' ? '' : catName(s.category_id), subcategory: subName(s.subcategory_id),
  })
  editing.value = reactive({ sound: s, item, saving: false, error: '' })
  try {
    const { data: blob } = await axios.get(`/api/v1/admin/sounds/${s.id}/audio`, { headers: props.headers(), responseType: 'blob' })
    const buffer = await decodeBlob(blob)
    item.buffer = buffer
    item.end = Math.round(buffer.duration * 100) / 100
  } catch {
    item.error = 'Audio konnte nicht geladen werden.'
  }
}

async function save() {
  const e = editing.value
  const { sound: s, item } = e
  e.saving = true
  e.error = ''
  try {
    const changes = {}
    if (item.name.trim() !== s.name) changes.name = item.name.trim()
    if (item.category.trim() !== (catName(s.category_id) === '—' ? '' : catName(s.category_id))) changes.category = item.category.trim()
    if (item.subcategory.trim() !== subName(s.subcategory_id) || changes.category) changes.subcategory = item.subcategory.trim()
    if (Object.keys(changes).length) await axios.patch(`/api/v1/admin/sounds/${s.id}`, changes, { headers: props.headers() })
    const full = item.buffer && item.start <= 0.005 && item.end >= item.buffer.duration - 0.005
    if (item.buffer && !full) {
      const form = new FormData()
      form.append('file', new Blob([encodeWav(item.buffer, item.start, item.end)], { type: 'audio/wav' }), 'snippet.wav')
      await axios.post(`/api/v1/admin/sounds/${s.id}/audio`, form, { headers: props.headers() })
    }
    notice.value = `„${item.name.trim()}“ gespeichert.`
    editing.value = null
    emit('changed')
    load()
  } catch (err) {
    e.error = err?.response?.data?.error || 'Speichern hat nicht geklappt.'
  } finally {
    if (editing.value) editing.value.saving = false
  }
}
</script>

<template>
  <section class="mt-4" aria-label="Freigegebene Sounds">
    <div class="flex flex-wrap items-end gap-3">
      <div class="flex-1 min-w-[12rem]">
        <label class="block font-mono text-xs text-ink-muted mb-1" for="admin-sound-search">SUCHEN</label>
        <input id="admin-sound-search" v-model="q" type="search" placeholder="Name …"
          class="w-full h-11 px-3 bg-panel text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
      </div>
      <div>
        <label class="block font-mono text-xs text-ink-muted mb-1" for="admin-sound-category">KATEGORIE</label>
        <select id="admin-sound-category" v-model="category"
          class="h-11 px-3 bg-panel text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none">
          <option value="">alle</option>
          <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.name }}</option>
        </select>
      </div>
    </div>
    <p v-if="notice" class="ml-reward mt-3" role="status">{{ notice }}</p>
    <p v-if="error" class="font-mono text-sm text-magenta mt-3" role="alert">{{ error }}</p>
    <p class="font-mono text-xs text-ink-muted mt-3" data-testid="admin-sound-count">{{ data.total }} Sounds</p>
    <div v-if="selected.length" class="mt-2 flex flex-wrap items-end gap-2 bg-tint-cyan border-2 border-cyan rounded-md p-3" data-testid="bulk-bar">
      <p class="w-full font-mono text-xs text-cyan">{{ selected.length }} ausgewählt · Kategorie für Auswahl setzen</p>
      <div class="flex-1 min-w-[10rem]"><label class="sr-only" for="bulk-category">Kategorie</label>
        <CategoryCombo id="bulk-category" v-model="bulkCat" :options="catOptions" input-class="bg-void h-11" /></div>
      <div class="flex-1 min-w-[10rem]"><label class="sr-only" for="bulk-subcategory">Unterkategorie</label>
        <CategoryCombo id="bulk-subcategory" v-model="bulkSub" :options="subOptions" input-class="bg-void h-11"
          @select="o => { if (o.category) bulkCat = o.category }" /></div>
      <button type="button" class="ml-btn ml-btn--primary ml-btn--sm min-h-11" :disabled="!bulkCat.trim()" @click="applyBulk">Für Auswahl setzen</button>
      <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" @click="selected = []">Auswahl aufheben</button>
    </div>

    <ul class="mt-2 flex flex-col gap-2" aria-label="Sounds">
      <li v-for="s in data.items" :key="s.id" :data-admin-sound="s.name"
        class="flex flex-wrap items-center gap-x-3 gap-y-2 bg-panel border-2 rounded-md px-3 py-2"
        :class="s.hidden ? 'border-line opacity-70' : 'border-line'">
        <input type="checkbox" class="size-5 accent-[var(--color-cyan)]" :value="s.id" v-model="selected" :aria-label="`${s.name} auswählen`" />
        <div class="flex-1 min-w-[10rem]">
          <p class="font-bold" :class="s.hidden ? 'text-ink-muted line-through' : 'text-ink'">{{ s.name }}</p>
          <p class="font-mono text-xs text-ink-muted">{{ catName(s.category_id) }}<template v-if="subName(s.subcategory_id)"> &gt; {{ subName(s.subcategory_id) }}</template> · {{ fmt(s.duration) }} s · {{ s.play_count }}×</p>
        </div>
        <span v-if="s.hidden" class="ml-tag text-ink-muted border border-line-strong">ZURÜCKGEZOGEN</span>
        <span v-if="s.has_original" class="ml-tag ml-tag--cyan">ZUGESCHNITTEN</span>
        <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" @click="edit(s)">Bearbeiten</button>
        <button v-if="!s.hidden" type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" @click="act(s, 'hide')">Zurückziehen</button>
        <button v-else type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" @click="act(s, 'show')">Wiederherstellen</button>
        <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11 text-magenta" @click="act(s, 'delete')" :aria-label="`${s.name} endgültig löschen`">Löschen</button>
      </li>
    </ul>
    <p v-if="!loading && !data.items.length" class="mt-4 text-ink-soft">Keine Sounds gefunden.</p>

    <nav v-if="pages > 1" class="mt-4 flex items-center gap-3 font-mono text-sm" aria-label="Seiten">
      <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="page === 0" @click="page--">← zurück</button>
      <span>Seite {{ page + 1 }} / {{ pages }}</span>
      <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="page >= pages - 1" @click="page++">weiter →</button>
    </nav>

    <!-- edit: trim with the upload editor, correct name/category -->
    <div v-if="editing" class="fixed inset-0 z-50 flex items-start md:items-center justify-center bg-void/85 overflow-y-auto p-3 md:p-8" @click.self="editing = null">
      <div role="dialog" aria-modal="true" aria-labelledby="edit-title" class="w-full max-w-[880px] bg-panel border-2 border-line-strong rounded-md shadow-[6px_6px_0_var(--color-magenta-hot)] p-4 md:p-6 flex flex-col gap-3">
        <p class="ml-label">// SOUND BEARBEITEN</p>
        <h2 id="edit-title" class="ml-display text-[20px] md:text-[28px]">{{ editing.sound.name }}</h2>
        <p class="font-mono text-xs text-ink-muted">Ausschnitt wählen (ziehen oder eintippen). Beim ersten Zuschnitt bleibt das Original als Sicherung.</p>
        <ul aria-label="Zuschnitt"><UploadItem :item="editing.item" :max-seconds="3600" :categories="categories" :subcategories="subcategories" @remove="editing = null" /></ul>
        <p v-if="editing.error" class="font-mono text-sm text-magenta" role="alert">{{ editing.error }}</p>
        <div class="flex flex-wrap gap-3 justify-end">
          <button v-if="editing.sound.has_original" type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11 me-auto"
            @click="act(editing.sound, 'restore'); editing = null">Original wiederherstellen</button>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" @click="editing = null">Abbrechen</button>
          <button type="button" class="ml-btn ml-btn--primary ml-btn--sm min-h-11" :disabled="editing.saving || !editing.item.name.trim()" @click="save">Speichern</button>
        </div>
      </div>
    </div>
  </section>
</template>
