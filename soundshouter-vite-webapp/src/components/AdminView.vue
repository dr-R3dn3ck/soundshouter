<script setup>
// Admin: sign in with the secret from config.toml, review uploads, approve or reject.
import { ref, reactive, computed, watch, onMounted, onBeforeUnmount } from 'vue'
import axios from '../js/axios'
import CategoryCombo from './CategoryCombo.vue'
import AdminSounds from './AdminSounds.vue'
import AdminCategories from './AdminCategories.vue'
import AdminServer from './AdminServer.vue'
import AdminParty from './AdminParty.vue'
import AdminMixer from './AdminMixer.vue'
import AdminTicker from './AdminTicker.vue'
import { partyEnabled } from '../js/party.js'
import { ADMIN_SECRET_KEY, ADMIN_HEADER, setAdminSecret, askForNotifications, pendingUploads } from '../js/admin.js'
import { categoryOptions, subcategoryOptions } from '../js/combo.js'

const props = defineProps({
    categories: { type: Array, default: () => [] },
    subcategories: { type: Array, default: () => [] },
})
const catOptions = computed(() => categoryOptions(props.categories))
const emit = defineEmits(['approved'])

const SECRET_KEY = ADMIN_SECRET_KEY
const HEADER = ADMIN_HEADER

function storedSecret() {
    try { return sessionStorage.getItem(SECRET_KEY) || '' } catch { return '' }
}

const secret = ref(storedSecret())
const signedIn = ref(false)
const secretInput = ref('')
const loginError = ref('')
const uploads = ref([])
const loading = ref(false)
const notice = ref('')
const audioUrls = reactive({})
const tab = ref('pending') // pending | sounds
// a new upload came in (live event): reload the list
watch(pendingUploads, () => { if (signedIn.value) load() })

const headers = () => ({ [HEADER]: secret.value })

function loginMessage(status) {
    if (status === 401) return 'Das Secret stimmt nicht.'
    if (status === 429) return 'Zu viele Fehlversuche. Warte eine Minute und versuch es dann noch einmal.'
    if (status === 403) return 'Admin-Funktionen sind aus. Trag in der config.toml unter [admin] ein secret ein und starte den Server neu.'
    return 'Der Server antwortet nicht.'
}

async function check(value) {
    await axios.get('/api/v1/admin/check', { headers: { [HEADER]: value } })
}

async function signIn() {
    loginError.value = ''
    try {
        await check(secretInput.value)
        secret.value = secretInput.value
        secretInput.value = ''
        setAdminSecret(secret.value)
        askForNotifications()
        signedIn.value = true
        await load()
    } catch (err) {
        loginError.value = loginMessage(err?.response?.status)
    }
}

function signOut() {
    setAdminSecret('')
    secret.value = ''
    signedIn.value = false
    uploads.value = []
    revokeAll()
}

async function load() {
    loading.value = true
    try {
        const { data } = await axios.get('/api/v1/admin/uploads', { headers: headers() })
        uploads.value = data.map(u => reactive({ ...u, edit: { name: u.name, category: u.category, subcategory: u.subcategory || '' }, busy: false, error: '' }))
    } catch (err) {
        if (err?.response?.status === 401) signOut()
        notice.value = loginMessage(err?.response?.status)
    } finally {
        loading.value = false
    }
}

async function listen(u) {
    if (audioUrls[u.id]) return
    try {
        const { data } = await axios.get(`/api/v1/admin/uploads/${u.id}/audio`, { headers: headers(), responseType: 'blob' })
        audioUrls[u.id] = URL.createObjectURL(data)
    } catch {
        u.error = 'Audio konnte nicht geladen werden.'
    }
}

function revokeAll() {
    for (const id of Object.keys(audioUrls)) {
        URL.revokeObjectURL?.(audioUrls[id])
        delete audioUrls[id]
    }
}

function drop(u) {
    uploads.value = uploads.value.filter(x => x !== u)
    if (audioUrls[u.id]) { URL.revokeObjectURL?.(audioUrls[u.id]); delete audioUrls[u.id] }
}

async function approve(u) {
    u.busy = true
    u.error = ''
    try {
        await axios.post(`/api/v1/admin/uploads/${u.id}/approve`, {
            name: u.edit.name, category: u.edit.category, subcategory: u.edit.subcategory,
        }, { headers: headers() })
        notice.value = `„${u.edit.name}“ ist freigegeben.`
        drop(u)
        emit('approved')
    } catch (err) {
        u.error = err?.response?.data?.error || 'Freigeben hat nicht geklappt.'
    } finally {
        u.busy = false
    }
}

async function reject(u) {
    u.busy = true
    try {
        await axios.delete(`/api/v1/admin/uploads/${u.id}`, { headers: headers() })
        notice.value = `„${u.name}“ wurde abgelehnt und gelöscht.`
        drop(u)
    } catch {
        u.error = 'Ablehnen hat nicht geklappt.'
    } finally {
        u.busy = false
    }
}

onMounted(async () => {
    if (!secret.value) return
    try {
        await check(secret.value)
        signedIn.value = true
        await load()
    } catch {
        signOut()
    }
})
onBeforeUnmount(revokeAll)

const fmt = s => (Math.round(s * 100) / 100).toFixed(2)
</script>

<template>
    <div class="max-w-[1100px] px-4 md:px-8 pt-6 md:pt-10 pb-28">
        <p class="ml-label max-md:text-xs">07 // ADMIN</p>
        <h1 class="ml-display text-[20px] sm:text-[28px] md:text-[40px] mt-1 md:mt-2">
            Neue Sounds <span class="ml-glitch inline-block text-magenta">freigeben</span>.
        </h1>

        <form v-if="!signedIn" class="mt-5 md:mt-8 max-w-md flex flex-col gap-3" @submit.prevent="signIn">
            <p class="text-ink-soft max-md:text-sm">Admins weisen sich mit dem Secret aus der Server-Konfiguration aus (<code class="font-mono text-cyan">[admin] secret</code> in der config.toml).</p>
            <label class="font-mono text-xs text-ink-muted" for="admin-secret">ADMIN-SECRET</label>
            <input id="admin-secret" v-model="secretInput" type="password" autocomplete="current-password" required
                class="h-12 px-3 bg-panel text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
            <p v-if="loginError" class="font-mono text-sm text-magenta" role="alert">{{ loginError }}</p>
            <button type="submit" class="ml-btn ml-btn--primary self-start">Anmelden →</button>
        </form>

        <template v-else>
            <div class="mt-4 md:mt-6 flex flex-wrap items-center gap-3">
                <p class="font-mono text-sm text-ink-muted">&gt; admin.login() ok · {{ uploads.length }} warten auf Freigabe</p>
                <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm ms-auto" @click="load">Neu laden</button>
                <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" @click="signOut">Abmelden</button>
            </div>
            <AdminServer :headers="headers" />
            <AdminMixer :headers="headers" />
            <AdminTicker :headers="headers" />
            <div class="mt-4 flex flex-wrap gap-2" role="tablist" aria-label="Admin">
                <button type="button" role="tab" :aria-selected="tab === 'pending' ? 'true' : 'false'" @click="tab = 'pending'"
                    class="min-h-11 px-4 rounded-md border-2 font-bold" :class="tab === 'pending' ? 'bg-magenta text-on-accent border-magenta' : 'border-line-strong text-ink hover:border-cyan'">
                    Ausstehend ({{ uploads.length }})</button>
                <button type="button" role="tab" :aria-selected="tab === 'sounds' ? 'true' : 'false'" @click="tab = 'sounds'"
                    class="min-h-11 px-4 rounded-md border-2 font-bold" :class="tab === 'sounds' ? 'bg-magenta text-on-accent border-magenta' : 'border-line-strong text-ink hover:border-cyan'">
                    Freigegebene Sounds</button>
                <button type="button" role="tab" :aria-selected="tab === 'categories' ? 'true' : 'false'" @click="tab = 'categories'"
                    class="min-h-11 px-4 rounded-md border-2 font-bold" :class="tab === 'categories' ? 'bg-magenta text-on-accent border-magenta' : 'border-line-strong text-ink hover:border-cyan'">
                    Kategorien</button>
                <button v-if="partyEnabled" type="button" role="tab" :aria-selected="tab === 'party' ? 'true' : 'false'" @click="tab = 'party'"
                    class="min-h-11 px-4 rounded-md border-2 font-bold" :class="tab === 'party' ? 'bg-magenta text-on-accent border-magenta' : 'border-line-strong text-ink hover:border-cyan'">
                    Party</button>
            </div>
            <AdminSounds v-if="tab === 'sounds'" :headers="headers" :categories="categories" :subcategories="subcategories" @changed="emit('approved')" />
            <AdminCategories v-else-if="tab === 'categories'" :headers="headers" @changed="emit('approved')" />
            <AdminParty v-else-if="tab === 'party'" :headers="headers" />
            <template v-else>
            <p v-if="notice" class="ml-reward mt-3" role="status">{{ notice }}</p>

            <p v-if="!loading && !uploads.length" class="mt-6 text-ink-soft">Nichts zu tun. Alle Uploads sind abgearbeitet.</p>

            <ul class="mt-4 flex flex-col gap-3 md:gap-4" aria-label="Uploads">
                <li v-for="u in uploads" :key="u.id" class="bg-panel border-2 border-line rounded-md md:rounded-lg p-3 md:p-5 flex flex-col gap-3" :data-upload="u.name">
                    <div class="flex flex-wrap items-center gap-2">
                        <span class="ml-tag ml-tag--cyan">{{ fmt(u.duration) }} S</span>
                        <span class="ml-tag ml-tag--magenta">NEU</span>
                        <span class="font-mono text-xs text-ink-muted">{{ u.created_at }} · {{ Math.round(u.size / 1024) }} KB<template v-if="u.uploader"> · von <span class="text-cyan" data-testid="uploader">{{ u.uploader }}</span></template></span>
                    </div>
                    <div class="grid gap-3 sm:grid-cols-3">
                        <div>
                            <label class="block font-mono text-xs text-ink-muted mb-1" :for="`a-name-${u.id}`">NAME</label>
                            <input :id="`a-name-${u.id}`" v-model="u.edit.name" maxlength="50"
                                class="w-full h-11 px-3 bg-void text-ink border-2 border-line rounded-md focus:border-cyan focus:outline-none" />
                        </div>
                        <div>
                            <label class="block font-mono text-xs text-ink-muted mb-1" :for="`a-cat-${u.id}`">KATEGORIE</label>
                            <CategoryCombo :id="`a-cat-${u.id}`" v-model="u.edit.category" :options="catOptions" input-class="bg-void h-11" />
                        </div>
                        <div>
                            <label class="block font-mono text-xs text-ink-muted mb-1" :for="`a-sub-${u.id}`">UNTERKATEGORIE</label>
                            <CategoryCombo :id="`a-sub-${u.id}`" v-model="u.edit.subcategory" input-class="bg-void h-11"
                                :options="subcategoryOptions(categories, subcategories, u.edit.category)"
                                @select="o => { if (o.category) u.edit.category = o.category }" />
                        </div>
                    </div>
                    <div class="flex flex-wrap items-center gap-3">
                        <audio v-if="audioUrls[u.id]" :src="audioUrls[u.id]" controls class="h-11 max-w-full"></audio>
                        <button v-else type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" @click="listen(u)">Anhören</button>
                        <div class="flex gap-3 ms-auto">
                            <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm min-h-11" :disabled="u.busy" @click="reject(u)">Ablehnen</button>
                            <button type="button" class="ml-btn ml-btn--primary ml-btn--sm min-h-11" :disabled="u.busy" @click="approve(u)">Freigeben</button>
                        </div>
                    </div>
                    <p v-if="u.error" class="font-mono text-sm text-magenta" role="alert">{{ u.error }}</p>
                </li>
            </ul>
            </template>
        </template>
    </div>
</template>
