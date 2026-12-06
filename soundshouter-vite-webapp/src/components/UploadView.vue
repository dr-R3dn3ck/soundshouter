<script setup>
// Upload form: one or more files, each with its own category/subcategory (searchable,
// the fields at the top set them for all files), trim each file; only the trimmed
// snippet (WAV) is sent to the server.
import { ref, reactive, computed, watch } from 'vue'
import CategoryCombo from './CategoryCombo.vue'
import { categoryOptions, subcategoryOptions, fold } from '../js/combo.js'
import axios from '../js/axios'
import { nickHeaders } from '../js/nick.js'
import { encodeWav, nameFromFile } from '../js/wav.js'
import UploadItem from './UploadItem.vue'
import MyUploads from './MyUploads.vue'
import { addUpload, refreshUploads } from '../js/myUploads.js'

const props = defineProps({
    categories: { type: Array, default: () => [] },
    subcategories: { type: Array, default: () => [] },
    maxSeconds: { type: Number, default: 30 },
    // injectable for tests; the browser's decoder by default
    decode: { type: Function, default: null },
})

const items = ref([])
const category = ref('')
const subcategory = ref('')
const dragOver = ref(false)
const sending = ref(false)
let nextKey = 1

const catOptions = computed(() => categoryOptions(props.categories))
const subOptions = computed(() => subcategoryOptions(props.categories, props.subcategories, category.value))
const isNew = name => name.trim() !== '' && !props.categories.some(c => fold(c.name) === fold(name))
const isNewCategory = computed(() => isNew(category.value))

// the fields at the top apply to all files
watch(category, v => items.value.forEach(i => { i.category = v }))
watch(subcategory, v => items.value.forEach(i => { i.subcategory = v }))
function onSharedSub(o) { if (o.category) category.value = o.category }
function applyToAll(item) {
    items.value.forEach(i => { i.category = item.category; i.subcategory = item.subcategory })
}

const pending = computed(() => items.value.filter(i => i.status !== 'done'))
const ready = computed(() => pending.value.length > 0 && !sending.value
    && pending.value.every(i => i.buffer && i.name.trim() && i.category.trim() && i.end - i.start > 0.05 && i.end - i.start <= props.maxSeconds + 0.005))
const missingCategory = computed(() => pending.value.some(i => !i.category.trim()))

async function decodeFile(file) {
    if (props.decode) return props.decode(file)
    const ctx = new (window.OfflineAudioContext || window.webkitOfflineAudioContext)(1, 1, 44100)
    return ctx.decodeAudioData(await file.arrayBuffer())
}

function addFiles(fileList) {
    for (const file of fileList) {
        const item = reactive({
            key: nextKey++, file, fileName: file.name, name: nameFromFile(file.name),
            buffer: null, start: 0, end: 0, status: 'new', message: '', error: '',
            category: category.value, subcategory: subcategory.value,
        })
        items.value.push(item)
        decodeFile(file).then(buffer => {
            item.buffer = buffer
            item.end = Math.round(Math.min(buffer.duration, props.maxSeconds) * 100) / 100
        }).catch(() => {
            item.error = 'Diese Datei kann ich nicht lesen. Ist das eine Audiodatei (mp3, wav, ogg, flac)?'
        })
    }
}

function onPick(e) {
    addFiles(e.target.files)
    e.target.value = ''
}

function onDrop(e) {
    dragOver.value = false
    addFiles(e.dataTransfer.files)
}

function remove(item) {
    items.value = items.value.filter(i => i !== item)
}

async function submit() {
    if (!ready.value) return
    sending.value = true
    for (const item of pending.value) {
        item.status = 'sending'
        const wav = encodeWav(item.buffer, item.start, item.end)
        const form = new FormData()
        form.append('name', item.name.trim())
        form.append('category', item.category.trim())
        form.append('subcategory', item.subcategory.trim())
        form.append('file', new Blob([wav], { type: 'audio/wav' }), 'snippet.wav')
        try {
            const res = await axios.post('/api/v1/uploads', form, { headers: nickHeaders() })
            item.status = 'done'
            // remember it for "Meine Uploads" (metadata only)
            addUpload({ token: res?.data?.token, name: item.name.trim(), category: item.category.trim(),
                        subcategory: item.subcategory.trim(), duration: Math.round((item.end - item.start) * 100) / 100 })
        } catch (err) {
            item.status = 'failed'
            item.message = err?.response?.data?.error || 'Hochladen hat nicht geklappt. Läuft der Server?'
        }
    }
    sending.value = false
    refreshUploads()
}

const doneCount = computed(() => items.value.filter(i => i.status === 'done').length)
</script>

<template>
    <div class="max-w-[960px] mx-auto px-2 sm:px-4 md:px-8 pt-3 md:pt-8 pb-28">
        <p class="ml-label max-md:text-xs">03 // HOCHLADEN</p>
        <h1 class="ml-display text-[20px] sm:text-[28px] md:text-[40px] mt-1 md:mt-2">
            Neue Sounds für <span class="ml-glitch inline-block text-magenta">alle</span>.
        </h1>
        <p class="text-ink-soft mt-2 max-w-[65ch] max-md:text-sm">
            Wähl eine oder mehrere Dateien, schneid dir den besten Teil raus (max. {{ maxSeconds }} s).
            Hochgeladen wird nur der Ausschnitt. Sichtbar wird er, sobald ein Admin ihn freigibt.
        </p>

        <form class="mt-5 md:mt-8 flex flex-col gap-4 md:gap-6" @submit.prevent="submit" novalidate>
            <div class="grid gap-3 md:gap-4 sm:grid-cols-2">
                <div>
                    <label class="block font-mono text-xs text-ink-muted mb-1" for="upload-category">KATEGORIE (FÜR ALLE)</label>
                    <CategoryCombo id="upload-category" v-model="category" :options="catOptions" />
                    <p v-if="isNewCategory" class="font-mono text-xs text-cyan mt-1">neue Kategorie, wird mit der Freigabe angelegt</p>
                </div>
                <div>
                    <label class="block font-mono text-xs text-ink-muted mb-1" for="upload-subcategory">UNTERKATEGORIE (OPTIONAL, FÜR ALLE)</label>
                    <CategoryCombo id="upload-subcategory" v-model="subcategory" :options="subOptions" @select="onSharedSub" />
                </div>
            </div>

            <label for="upload-files"
                class="flex flex-col items-center justify-center gap-2 min-h-32 p-6 text-center border-2 border-dashed rounded-md md:rounded-lg cursor-pointer transition-colors"
                :class="dragOver ? 'border-cyan bg-tint-cyan' : 'border-line-strong hover:border-cyan'"
                @dragover.prevent="dragOver = true" @dragleave="dragOver = false" @drop.prevent="onDrop">
                <span class="font-medium text-ink">Dateien wählen oder hierher ziehen</span>
                <span class="font-mono text-xs text-ink-muted">mp3, wav, ogg, flac · mehrere auf einmal</span>
                <input id="upload-files" type="file" accept="audio/*,.mp3,.wav,.ogg,.flac" multiple class="sr-only" @change="onPick" />
            </label>

            <ul v-if="items.length" class="flex flex-col gap-3 md:gap-4" aria-label="Dateien">
                <UploadItem v-for="item in items" :key="item.key" :item="item" :max-seconds="maxSeconds"
                    :categories="categories" :subcategories="subcategories" :several="items.length > 1"
                    @remove="remove(item)" @apply-all="applyToAll(item)" />
            </ul>

            <div class="flex flex-wrap items-center gap-3">
                <button type="submit" class="ml-btn ml-btn--primary" :disabled="!ready"
                    :class="!ready ? 'opacity-50 cursor-not-allowed hover:transform-none hover:shadow-none' : ''">
                    {{ pending.length > 1 ? `${pending.length} Sounds hochladen` : 'Hochladen' }} →
                </button>
                <p v-if="doneCount" class="ml-reward" role="status">+{{ doneCount }} HOCHGELADEN · DANKE</p>
                <p v-else-if="items.length && missingCategory" class="font-mono text-xs text-ink-muted">Kategorie fehlt noch.</p>
            </div>
        </form>

        <MyUploads />
    </div>
</template>
