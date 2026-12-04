<script setup>
// One file in the upload form: name, waveform with start/end handles, preview.
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { peaks } from '../js/wav.js'
import CategoryCombo from './CategoryCombo.vue'
import { categoryOptions, subcategoryOptions, fold } from '../js/combo.js'

const props = defineProps({
    item: Object,        // { key, fileName, name, buffer, start, end, status, message, category, subcategory }
    maxSeconds: Number,
    categories: { type: Array, default: () => [] },
    subcategories: { type: Array, default: () => [] },
    several: Boolean,    // more than one file: offer "für alle übernehmen"
})
defineEmits(['remove', 'apply-all'])

const catOptions = computed(() => categoryOptions(props.categories))
const subOptions = computed(() => subcategoryOptions(props.categories, props.subcategories, props.item.category))
const newCategory = computed(() => props.item.category.trim() !== '' && !props.categories.some(c => fold(c.name) === fold(props.item.category)))
function onSub(o) { if (o.category) props.item.category = o.category }

const canvas = ref(null)
const playing = ref(false)
let ctx = null
let source = null

const duration = computed(() => props.item.buffer ? props.item.buffer.duration : 0)
const length = computed(() => Math.max(0, props.item.end - props.item.start))
const tooLong = computed(() => length.value > props.maxSeconds + 0.005)
const fmt = s => (Math.round(s * 100) / 100).toFixed(2)

// keep start/end valid when they are typed in
function clamp() {
    const d = duration.value
    let { start, end } = props.item
    start = Math.min(Math.max(0, Number(start) || 0), d)
    end = Math.min(Math.max(0, Number(end) || 0), d)
    if (end < start) [start, end] = [end, start]
    props.item.start = Math.round(start * 100) / 100
    props.item.end = Math.round(end * 100) / 100
}

function draw() {
    const el = canvas.value
    const g = el && el.getContext && el.getContext('2d')
    if (!g || !props.item.buffer) return
    const w = el.width = el.clientWidth * (window.devicePixelRatio || 1)
    const h = el.height = el.clientHeight * (window.devicePixelRatio || 1)
    const css = getComputedStyle(el)
    const color = n => css.getPropertyValue(n).trim()
    g.clearRect(0, 0, w, h)
    const d = duration.value || 1
    const x0 = props.item.start / d * w
    const x1 = props.item.end / d * w
    g.fillStyle = color('--color-tint-magenta')
    g.fillRect(x0, 0, x1 - x0, h)
    const p = peaks(props.item.buffer, Math.max(1, Math.floor(w / 3)))
    const loudest = Math.max(...p, 1e-6) // normalise, so quiet files are visible too
    p.forEach((v, i) => {
        const x = i * 3
        const bar = Math.max(1, v / loudest * h * 0.9)
        g.fillStyle = x >= x0 && x <= x1 ? color('--color-magenta') : color('--color-line-strong')
        g.fillRect(x, (h - bar) / 2, 2, bar)
    })
    g.fillStyle = color('--color-cyan')
    g.fillRect(x0 - 1, 0, 3, h)
    g.fillRect(x1 - 1, 0, 3, h)
}

// drag on the waveform: moves the nearer handle
let dragging = null
function timeAt(e) {
    const r = canvas.value.getBoundingClientRect()
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * duration.value
}
function down(e) {
    if (!props.item.buffer) return
    const t = timeAt(e)
    dragging = Math.abs(t - props.item.start) <= Math.abs(t - props.item.end) ? 'start' : 'end'
    canvas.value.setPointerCapture?.(e.pointerId)
    move(e)
}
function move(e) {
    if (!dragging) return
    props.item[dragging] = Math.round(timeAt(e) * 100) / 100
    clamp()
}
function up() { dragging = null }

function stop() {
    try { source?.stop() } catch { /* already stopped */ }
    source = null
    playing.value = false
}

async function preview() {
    if (playing.value) return stop()
    ctx = ctx || new (window.AudioContext || window.webkitAudioContext)()
    source = ctx.createBufferSource()
    source.buffer = props.item.buffer
    source.connect(ctx.destination)
    source.onended = () => { playing.value = false }
    source.start(0, props.item.start, length.value)
    playing.value = true
}

watch(() => [props.item.start, props.item.end, props.item.buffer], () => nextTick(draw))
onMounted(() => { draw(); window.addEventListener('resize', draw) })
onBeforeUnmount(() => { stop(); window.removeEventListener('resize', draw); ctx?.close?.() })
</script>

<template>
    <li class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-5 flex flex-col gap-3" :data-file="item.fileName">
        <div class="flex items-start gap-3">
            <div class="flex-1 min-w-0">
                <label class="block font-mono text-xs text-ink-muted mb-1" :for="`name-${item.key}`">NAME</label>
                <input :id="`name-${item.key}`" v-model="item.name" maxlength="50" required
                    class="w-full h-11 px-3 bg-void text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
                <p class="font-mono text-xs text-ink-muted mt-1 truncate">{{ item.fileName }}</p>
                <div class="grid gap-2 sm:grid-cols-2 mt-2">
                    <div>
                        <label class="block font-mono text-xs text-ink-muted mb-1" :for="`cat-${item.key}`">KATEGORIE</label>
                        <CategoryCombo :id="`cat-${item.key}`" v-model="item.category" :options="catOptions" input-class="bg-void h-11" />
                        <p v-if="newCategory" class="font-mono text-xs text-cyan mt-1">neu, wird mit der Freigabe angelegt</p>
                    </div>
                    <div>
                        <label class="block font-mono text-xs text-ink-muted mb-1" :for="`sub-${item.key}`">UNTERKATEGORIE</label>
                        <CategoryCombo :id="`sub-${item.key}`" v-model="item.subcategory" :options="subOptions" input-class="bg-void h-11" @select="onSub" />
                    </div>
                </div>
                <button v-if="several" type="button" @click="$emit('apply-all')"
                    class="mt-2 min-h-11 px-3 font-mono text-xs text-cyan underline underline-offset-4">Kategorie für alle übernehmen</button>
            </div>
            <button type="button" @click="$emit('remove')" :aria-label="`${item.fileName} entfernen`" title="Entfernen"
                class="inline-flex items-center justify-center size-11 shrink-0 rounded-sm border-2 border-line-strong text-ink-muted hover:border-cyan hover:text-ink">
                <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
            </button>
        </div>

        <p v-if="item.error" class="font-mono text-sm text-magenta" role="alert">{{ item.error }}</p>
        <template v-else-if="item.buffer">
            <canvas ref="canvas" class="w-full h-24 md:h-28 rounded-sm bg-void cursor-ew-resize touch-none"
                role="img" :aria-label="`Wellenform, Ausschnitt ${fmt(item.start)} bis ${fmt(item.end)} Sekunden`"
                @pointerdown="down" @pointermove="move" @pointerup="up" @pointercancel="up"></canvas>
            <div class="flex flex-wrap items-end gap-3">
                <div>
                    <label class="block font-mono text-xs text-ink-muted mb-1" :for="`start-${item.key}`">START (S)</label>
                    <input :id="`start-${item.key}`" type="number" min="0" :max="fmt(duration)" step="0.01" v-model.number="item.start" @change="clamp"
                        class="w-24 h-11 px-2 font-mono bg-void text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
                </div>
                <div>
                    <label class="block font-mono text-xs text-ink-muted mb-1" :for="`end-${item.key}`">ENDE (S)</label>
                    <input :id="`end-${item.key}`" type="number" min="0" :max="fmt(duration)" step="0.01" v-model.number="item.end" @change="clamp"
                        class="w-24 h-11 px-2 font-mono bg-void text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
                </div>
                <button type="button" @click="preview" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11">
                    {{ playing ? 'Stopp' : 'Ausschnitt anhören' }}
                </button>
                <p class="font-mono text-sm ms-auto" :class="tooLong ? 'text-magenta' : 'text-ink-muted'" data-testid="length">
                    {{ fmt(length) }} s von {{ fmt(duration) }} s<span v-if="tooLong"> · max. {{ maxSeconds }} s</span>
                </p>
            </div>
        </template>
        <p v-else class="font-mono text-sm text-ink-muted">&gt; lese datei <span class="ml-cursor"></span></p>

        <p v-if="item.status === 'done'" class="ml-reward" role="status">HOCHGELADEN · WARTET AUF FREIGABE</p>
        <p v-else-if="item.status === 'failed'" class="font-mono text-sm text-magenta" role="alert">{{ item.message }}</p>
        <p v-else-if="item.status === 'sending'" class="font-mono text-sm text-ink-muted" role="status">&gt; lade hoch <span class="ml-cursor"></span></p>
    </li>
</template>
