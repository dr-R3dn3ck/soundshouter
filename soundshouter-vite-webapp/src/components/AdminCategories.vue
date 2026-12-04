<script setup>
// Admin: categories and subcategories. Rename, move a subcategory to another category,
// delete empty ones, merge one category into another. Icons follow from the names.
import { ref, onMounted } from 'vue'
import axios from '../js/axios'
import CategoryIcon from './CategoryIcon.vue'

const props = defineProps({ headers: { type: Function, required: true } })
const emit = defineEmits(['changed'])

const cats = ref([])
const names = ref({})      // 'c<id>' / 's<id>' -> edited name
const mergeInto = ref({})  // category id -> target id
const notice = ref('')
const error = ref('')

async function load() {
  const { data } = await axios.get('/api/v1/admin/categories', { headers: props.headers() })
  cats.value = data
  const n = {}
  data.forEach(c => { n['c' + c.id] = c.name; c.subcategories.forEach(s => { n['s' + s.id] = s.name }) })
  names.value = n
}
onMounted(load)

async function run(fn, ok) {
  error.value = ''
  try {
    await fn()
    notice.value = ok
    emit('changed')
    await load()
  } catch (e) {
    error.value = e?.response?.data?.error || 'Das hat nicht geklappt.'
  }
}
const h = () => ({ headers: props.headers() })
const renameCat = c => run(() => axios.patch(`/api/v1/admin/categories/${c.id}`, { name: names.value['c' + c.id] }, h()), `Kategorie heißt jetzt „${names.value['c' + c.id]}“.`)
const deleteCat = c => run(() => axios.delete(`/api/v1/admin/categories/${c.id}`, h()), `„${c.name}“ gelöscht.`)
function mergeCat(c) {
  const into = Number(mergeInto.value[c.id])
  const target = cats.value.find(x => x.id === into)
  if (!target || !confirm(`„${c.name}“ in „${target.name}“ zusammenführen? Alle Sounds wandern mit.`)) return
  run(() => axios.post(`/api/v1/admin/categories/${c.id}/merge`, { into }, h()), `„${c.name}“ ist jetzt Teil von „${target.name}“.`)
}
const renameSub = s => run(() => axios.patch(`/api/v1/admin/subcategories/${s.id}`, { name: names.value['s' + s.id] }, h()), `Unterkategorie heißt jetzt „${names.value['s' + s.id]}“.`)
function moveSub(s, catId) {
  const target = cats.value.find(x => x.id === Number(catId))
  if (!target) return
  run(() => axios.patch(`/api/v1/admin/subcategories/${s.id}`, { category_id: target.id }, h()), `„${s.name}“ liegt jetzt in „${target.name}“.`)
}
const deleteSub = s => run(() => axios.delete(`/api/v1/admin/subcategories/${s.id}`, h()), `„${s.name}“ gelöscht.`)
const empty = c => c.sounds === 0
</script>

<template>
  <section class="mt-4" aria-label="Kategorien verwalten">
    <p v-if="notice" class="ml-reward" role="status">{{ notice }}</p>
    <p v-if="error" class="font-mono text-sm text-magenta mt-2" role="alert">{{ error }}</p>
    <ul class="mt-3 flex flex-col gap-3">
      <li v-for="c in cats" :key="c.id" :data-admin-category="c.name" class="bg-panel border-2 border-line rounded-md p-3 flex flex-col gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <CategoryIcon :name="names['c' + c.id]" />
          <label class="sr-only" :for="`cat-name-${c.id}`">Name der Kategorie {{ c.name }}</label>
          <input :id="`cat-name-${c.id}`" v-model="names['c' + c.id]" maxlength="50"
            class="flex-1 min-w-[10rem] h-11 px-3 bg-void text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
          <span class="font-mono text-xs text-ink-muted">{{ c.sounds }} Sounds</span>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="names['c' + c.id] === c.name" @click="renameCat(c)">Umbenennen</button>
          <select :aria-label="`${c.name} zusammenführen mit`" v-model="mergeInto[c.id]" class="h-11 px-2 bg-void text-ink border-2 border-line rounded-md">
            <option :value="undefined">zusammenführen mit …</option>
            <option v-for="o in cats.filter(x => x.id !== c.id)" :key="o.id" :value="o.id">{{ o.name }}</option>
          </select>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="!mergeInto[c.id]" @click="mergeCat(c)">Zusammenführen</button>
          <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11 text-magenta" :disabled="!empty(c)" :title="empty(c) ? '' : 'nur leere Kategorien'"
            @click="deleteCat(c)" :aria-label="`Kategorie ${c.name} löschen`">Löschen</button>
        </div>
        <ul v-if="c.subcategories.length" class="flex flex-col gap-2 ps-4 md:ps-8 border-s-2 border-line">
          <li v-for="s in c.subcategories" :key="s.id" :data-admin-subcategory="s.name" class="flex flex-wrap items-center gap-2">
            <label class="sr-only" :for="`sub-name-${s.id}`">Name der Unterkategorie {{ s.name }}</label>
            <input :id="`sub-name-${s.id}`" v-model="names['s' + s.id]" maxlength="50"
              class="flex-1 min-w-[8rem] h-11 px-3 bg-void text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
            <span class="font-mono text-xs text-ink-muted">{{ s.sounds }} Sounds</span>
            <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="names['s' + s.id] === s.name" @click="renameSub(s)">Umbenennen</button>
            <select :aria-label="`${s.name} verschieben nach`" class="h-11 px-2 bg-void text-ink border-2 border-line rounded-md"
              @change="e => { moveSub(s, e.target.value); e.target.value = '' }">
              <option value="">verschieben nach …</option>
              <option v-for="o in cats.filter(x => x.id !== c.id)" :key="o.id" :value="o.id">{{ o.name }}</option>
            </select>
            <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11 text-magenta" :disabled="s.sounds > 0"
              @click="deleteSub(s)" :aria-label="`Unterkategorie ${s.name} löschen`">Löschen</button>
          </li>
        </ul>
      </li>
    </ul>
  </section>
</template>
