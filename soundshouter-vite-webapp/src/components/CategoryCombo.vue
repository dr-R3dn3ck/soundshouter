<script setup>
// Searchable choice (ARIA combobox with listbox): typing filters live (case, umlauts
// and accents do not matter), ↑/↓ move, Enter takes, Esc closes. If nothing matches
// exactly, "+ Neu anlegen: <Text>" keeps the typed text (created with the approval).
import { ref, computed, watch } from 'vue'
import CategoryIcon from './CategoryIcon.vue'
import { filterOptions, offersNew } from '../js/combo.js'

const props = defineProps({
  modelValue: { type: String, default: '' },
  options: { type: Array, default: () => [] }, // {key, label, value, icon?, category?}
  id: { type: String, required: true },
  placeholder: { type: String, default: 'suchen oder neu eingeben' },
  inputClass: { type: String, default: 'bg-panel h-12' },
})
const emit = defineEmits(['update:modelValue', 'select'])

const open = ref(false)
const active = ref(-1)
const query = ref(props.modelValue)
watch(() => props.modelValue, v => { if (v !== query.value) query.value = v })

const listId = computed(() => props.id + '-list')
const shown = computed(() => {
  const hits = filterOptions(props.options, query.value)
  const extra = offersNew(props.options, query.value) ? [{ key: 'new', label: `+ Neu anlegen: ${query.value.trim()}`, value: query.value.trim(), isNew: true }] : []
  return [...hits, ...extra]
})
const optId = i => `${props.id}-opt-${i}`

function onInput(e) {
  query.value = e.target.value
  emit('update:modelValue', query.value)
  open.value = true
  active.value = shown.value.length ? 0 : -1
}
function choose(o) {
  query.value = o.value
  emit('update:modelValue', o.value)
  emit('select', o)
  open.value = false
  active.value = -1
}
function onKey(e) {
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    if (!open.value) { open.value = true; active.value = 0; return }
    active.value = Math.min(shown.value.length - 1, active.value + 1)
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    active.value = Math.max(0, active.value - 1)
  } else if (e.key === 'Enter') {
    if (open.value && shown.value[active.value]) { e.preventDefault(); choose(shown.value[active.value]) }
  } else if (e.key === 'Escape') {
    if (open.value) { e.preventDefault(); e.stopPropagation(); open.value = false }
  }
}
function onFocus(e) {
  open.value = true
  // phones: keep the list above the keyboard and the icon bar
  try { e.target.scrollIntoView({ block: 'center', behavior: 'smooth' }) } catch { /* old browsers */ }
}
watch(active, i => {
  const el = typeof document !== 'undefined' && document.getElementById(optId(i))
  if (el && el.scrollIntoView) el.scrollIntoView({ block: 'nearest' })
})
</script>

<template>
  <div class="relative">
    <input :id="id" type="text" role="combobox" autocomplete="off" maxlength="50"
      :value="query" :placeholder="placeholder"
      :aria-expanded="open && shown.length ? 'true' : 'false'" :aria-controls="listId" aria-autocomplete="list"
      :aria-activedescendant="open && active >= 0 ? optId(active) : undefined"
      class="w-full px-3 text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" :class="inputClass"
      @input="onInput" @keydown="onKey" @focus="onFocus" @blur="open = false" @click="open = true" />
    <ul v-show="open && shown.length" :id="listId" role="listbox"
      class="absolute z-40 left-0 right-0 mt-1 max-h-[min(50vh,280px)] overflow-y-auto bg-panel border-2 border-line-strong rounded-md shadow-[4px_4px_0_var(--color-magenta-hot)] py-1">
      <li v-for="(o, i) in shown" :key="o.key" :id="optId(i)" role="option" :aria-selected="i === active ? 'true' : 'false'"
        class="flex items-center gap-2 min-h-11 px-3 cursor-pointer text-[15px]"
        :class="[i === active ? 'bg-tint-cyan text-ink' : 'text-ink-soft', o.isNew ? 'font-mono text-cyan text-sm' : '']"
        @mousedown.prevent="choose(o)" @mousemove="active = i">
        <CategoryIcon v-if="o.icon" :name="o.icon" />
        <span class="truncate">{{ o.label }}</span>
      </li>
    </ul>
  </div>
</template>
