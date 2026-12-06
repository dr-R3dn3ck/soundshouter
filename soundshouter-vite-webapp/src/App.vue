<template>
  <div class="min-h-screen bg-void text-ink">
    <header class="sticky top-0 z-[45]">
      <NavBar :view="view" @type-Event="onSearch" @egg="eggOpen = true" @nick="nickOpen = true" />
    </header>

    <!-- easter egg: logo 5x or Konami code; component and game are loaded on demand -->
    <TreffEgg v-if="eggOpen" @close="eggOpen = false" @nick="nickOpen = true" />
    <NickDialog v-if="nickOpen" @close="nickOpen = false" />
    <AdminDock v-if="dockOpen && adminSecret" @close="dockOpen = false" />

    <!-- live events: toast on phones (the ticker is hidden there), announced for screen readers everywhere -->
    <div v-if="toast" :key="toast.id" data-testid="live-toast"
      class="md:hidden fixed left-3 right-3 bottom-[84px] z-40 px-4 py-3 rounded-md bg-magenta text-on-accent font-mono text-sm font-bold shadow-[4px_4px_0_var(--color-on-accent)] truncate"
      aria-hidden="true">+++ {{ toast.text }}</div>
    <p class="sr-only" aria-live="polite">{{ toast ? toast.text : '' }}</p>

    <!-- server state and errors: paused by an admin, lists not loaded, live connection lost, failed SHOUT -->
    <div class="fixed bottom-[148px] md:bottom-24 left-3 right-3 z-40 flex flex-col-reverse items-center gap-2 pointer-events-none">
      <p v-if="paused" data-testid="paused-banner" role="status"
        class="pointer-events-auto max-w-full px-4 py-2 rounded-md bg-panel border-2 border-magenta text-ink font-mono text-sm font-bold shadow-[4px_4px_0_var(--color-magenta)]">
        ❚❚ Wiedergabe pausiert. Ein Admin hat die Lautsprecher stummgeschaltet.</p>
      <p v-if="loadFailed" data-testid="load-error" role="alert"
        class="pointer-events-auto max-w-full px-4 py-2 rounded-md bg-panel border-2 border-magenta text-ink font-mono text-sm flex flex-wrap items-center gap-3">
        Die Sounds konnten nicht geladen werden.
        <button type="button" class="ml-btn ml-btn--ghost ml-btn--sm" @click="reloadAll">Nochmal versuchen</button></p>
      <p v-else-if="liveConnected === false" data-testid="offline-banner" role="status"
        class="pointer-events-auto max-w-full px-4 py-2 rounded-md bg-panel border-2 border-line-strong text-ink-soft font-mono text-sm">
        Verbindung zum Server getrennt. Ich versuche es weiter …</p>
      <a v-if="adminNotice && adminSecret" :key="adminNotice.id" href="#admin" data-testid="admin-notice" role="status"
        class="pointer-events-auto max-w-full px-4 py-2 rounded-md bg-malz text-on-accent font-mono text-sm font-bold shadow-[4px_4px_0_var(--color-on-accent)]">
        {{ adminNotice.text }} Zur Freigabe →</a>
      <p v-if="errorNotice" :key="errorNotice.id" data-testid="error-toast" role="alert"
        class="pointer-events-auto max-w-full px-4 py-2 rounded-md bg-magenta text-on-accent font-mono text-sm font-bold shadow-[4px_4px_0_var(--color-on-accent)]">
        {{ errorNotice.text }}</p>
    </div>

    <main>
      <SoundTable v-if="view === 'sounds'" :barState="sideBarState">
        <template #heading>
          <FavoritesBar :sounds="favoriteSounds" @shout="shoutNow" />
          <p id="sounds-label" class="ml-label max-md:text-xs">02 // SOUNDS<span v-if="selectedCategoryName"> // {{ selectedCategoryName.toUpperCase() }}</span></p>
          <h1 class="ml-display text-[20px] sm:text-[28px] md:text-[40px] mt-1 md:mt-2">
            Such dir was zum <span class="ml-glitch inline-block text-magenta">Shouten</span> aus.
          </h1>
        </template>
        <template #soundelements>
          <tr v-if="loadingSounds">
            <td colspan="5" class="px-6 py-8 font-mono text-sm text-ink-muted">
              &gt; lade sounds <span class="ml-cursor"></span>
            </td>
          </tr>
          <SoundElement
            v-else
            v-for="sound in soundsFiltered"
            :key="sound.id"
            :id="sound.id"
            :name="sound.name"
            :duration="sound.duration"
            :play_count="sound.play_count"
            :category_id="sound.category_id"
            :category="categoryName(sound.category_id)"
            :subcategory_id="sound.subcategory_id"
            @emit-shout-event="shoutNow"
          />
        </template>
      </SoundTable>
      <div v-else class="min-h-screen" :class="sideBarState ? 'lg:ml-64' : 'lg:ml-16'">
        <UploadView v-if="view === 'upload'" :categories="categories" :subcategories="subcategories" />
        <AdminView v-else-if="view === 'admin'" :categories="categories" :subcategories="subcategories" @approved="reloadAll" />
        <LeaderboardView v-else-if="view === 'leaderboard'" @nick="nickOpen = true" />
        <KellerView v-else-if="view === 'keller'" @nick="nickOpen = true" />
        <PartyView v-else-if="view === 'party'" @nick="nickOpen = true" />
      </div>
    </main>

    <SideBar
      :barState="sideBarState"
      :admin="!!adminSecret"
      :pending="pendingUploads || 0"
      :party="partyEnabled"
      @switch-side-bar-state="changeSideBarState"
      @settings="dockOpen = true"
    >
      <template #element>
        <li v-if="loadingCategories" class="px-3 py-2 font-mono text-sm text-ink-muted">
          &gt; lade kategorien <span class="ml-cursor"></span>
        </li>
        <SideBarElement
          v-else
          v-for="category in quickCategories"
          :key="category.id"
          :name="category.name"
          :id="category.id"
          :active="view === 'sounds' && category.id === selectedCategory"
          :compact="!sideBarState"
          @click-cat-event="onCategory"
        />
      </template>
    </SideBar>

    <footer
      class="bg-panel border-t-2 border-line sticky bottom-0 z-20"
      :class="sideBarState ? 'lg:ml-64' : 'lg:ml-16'"
    >
      <!-- phones/tablets: favourites + categories as an icon bar, always reachable at the bottom -->
      <ul v-if="(!loadingCategories && quickCategories.length) || adminSecret" class="lg:hidden flex gap-1 overflow-x-auto px-2 py-2" aria-label="Kategorien">
        <li v-if="adminSecret" class="shrink-0 relative">
          <button type="button" @click="dockOpen = true" aria-label="Admin-Steuerung öffnen" title="Steuerung"
            class="inline-flex items-center justify-center size-11 rounded-sm border-2 border-line-strong text-cyan hover:border-cyan">
            <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0" />
              <circle cx="16" cy="6" r="2" /><circle cx="10" cy="12" r="2" /><circle cx="18" cy="18" r="2" />
            </svg>
          </button>
          <span v-if="pendingUploads" class="absolute -top-1 -right-1 min-w-5 h-5 px-1 rounded-full bg-malz text-on-accent font-mono text-xs font-bold flex items-center justify-center">{{ pendingUploads }}</span>
        </li>
        <li v-for="category in quickCategories" :key="category.id" class="shrink-0">
          <button type="button" @click="onCategory(category.id, $event)"
            :aria-label="category.name" :title="category.name"
            :aria-pressed="view === 'sounds' && category.id === selectedCategory ? 'true' : 'false'"
            class="inline-flex items-center justify-center size-11 rounded-sm border-2 transition-colors"
            :class="view === 'sounds' && category.id === selectedCategory ? 'bg-magenta text-on-accent border-magenta'
              : category.id === FAVORITES_ID ? 'text-magenta border-transparent hover:border-cyan' : 'text-ink border-transparent hover:border-cyan'">
            <CategoryIcon :name="category.name" />
          </button>
        </li>
      </ul>
      <template v-if="view === 'sounds'">
        <div v-if="loadingSubcategories" class="px-8 py-6 font-mono text-sm text-ink-muted">
          &gt; lade unterkategorien <span class="ml-cursor"></span>
        </div>
        <Footer v-else :subCatProps="subcategoriesFiltered" />
      </template>
    </footer>
  </div>
</template>

<script setup>
import { ref, onMounted, onBeforeUnmount, provide } from 'vue'
import { initFlowbite } from 'flowbite'

import NavBar from './components/NavBar.vue'
import SoundTable from './components/SoundTable.vue'
import SoundElement from './components/SoundElement.vue'
import SideBar from './components/SideBar.vue'
import SideBarElement from './components/SideBarElement.vue'
import Footer from './components/Footer.vue'
import CategoryIcon from './components/CategoryIcon.vue'
import FavoritesBar from './components/FavoritesBar.vue'
import UploadView from './components/UploadView.vue'
import AdminView from './components/AdminView.vue'
import { computed, watch } from 'vue'
import { favorites, pruneFavorites } from './js/favorites.js'
import { defineAsyncComponent } from 'vue'
import { createKonami, isTypingTarget } from './js/treff.js'
import NickDialog from './components/NickDialog.vue'
import LeaderboardView from './components/LeaderboardView.vue'
import PartyView from './components/PartyView.vue'
import AdminDock from './components/AdminDock.vue'
import { adminSecret, pendingUploads, adminNotice, onUploadsEvent } from './js/admin.js'
import { checkParty, partyChanged, partyEnabled, partyVersion, refreshPartyNow } from './js/party.js'
import { connectLive, pushEvent, toast, loadTicker, setTickerLines } from './js/live.js'
import { markEggPending, clearEggPending, eggWasPending } from './js/update.js'
import { boardChanged } from './js/leaderboard.js'
import { paused, liveConnected, loadFailed, errorNotice, loadStatus } from './js/status.js'
import axios from './js/axios'

const TreffEgg = defineAsyncComponent(() => import('./components/TreffEgg.vue'))
const KellerView = defineAsyncComponent(() => import('./components/KellerView.vue'))
const nickOpen = ref(false)
const dockOpen = ref(false)
// the sidebar shows what plays: reload it when the party changes (debounced)
let nowTimer = null
watch(partyVersion, () => { clearTimeout(nowTimer); nowTimer = setTimeout(() => partyEnabled.value && refreshPartyNow(axios), 200) })
let disconnectLive = () => {}
const eggOpen = ref(false)
// if loading the egg fails because this tab knows an outdated build, the page reloads
// (js/update.js) and opens the egg again
watch(eggOpen, open => { if (open) markEggPending(); else clearEggPending() })
const konami = createKonami()
function onEggKey(e) {
  if (eggOpen.value || isTypingTarget(e.target)) return
  if (konami.key(e.code)) eggOpen.value = true
}

import {
  categories,
  filterSounds,
  soundsFiltered,
  subcategoriesFiltered,
  filterSubCategories,
  filterSoundsBySubCatergorie,
  shoutNow,
  getSounds,
  getCategories,
  getSubcategories,
  sounds,
  subcategories,
  filterFavorites,
  reloadAll
} from './js/data.js'

// pseudo category id for the favourites entry in the quick selection
const FAVORITES_ID = -1

// views: #upload, #admin, everything else is the sound list
const VIEWS = ['upload', 'admin', 'leaderboard', 'keller', 'party']
const view = ref('sounds')
function readView() {
  const h = window.location.hash.replace(/^#/, '')
  const next = VIEWS.includes(h) ? h : 'sounds'
  if (next !== view.value && typeof window.scrollTo === 'function') {
    try { window.scrollTo(0, 0) } catch { /* not supported (tests) */ }
  }
  view.value = next
}
function showSounds() {
  if (view.value !== 'sounds') window.location.hash = ''
  view.value = 'sounds'
}

const favoriteSounds = computed(() => favorites.value
  .map(id => sounds.value.find(s => s.id === id))
  .filter(Boolean))

const quickCategories = computed(() => [
  ...(favoriteSounds.value.length ? [{ id: FAVORITES_ID, name: 'Favoriten' }] : []),
  ...categories.value,
])

// Local reactive sidebar state
const sideBarState = ref(true)

// Currently selected category (highlighted in the sidebar)
const selectedCategory = ref(null)

function onCategory(id, event) {
  showSounds()
  selectedCategory.value = id
  if (id === FAVORITES_ID) {
    subcategoriesFiltered.value.length = 0
    filterFavorites()
  } else {
    filterSubCategories(id, event)
  }
}

// keep the favourites view current when a heart is toggled there
watch(favorites, () => {
  if (selectedCategory.value === FAVORITES_ID) {
    filterFavorites()
    if (!favoriteSounds.value.length) onSearch('')
  }
})

function onSearch(filter) {
  selectedCategory.value = null
  filterSounds(filter)
}

const selectedCategoryName = computed(() => categoryName(selectedCategory.value))

function categoryName(id) {
  if (id === FAVORITES_ID) return 'Favoriten'
  const category = categories.value.find(c => c.id === id)
  return category ? category.name : undefined
}

// Loading states
const loadingSounds = ref(true)
const loadingCategories = ref(true)
const loadingSubcategories = ref(true)

function changeSideBarState() {
  sideBarState.value = !sideBarState.value
}

// Auto-collapse on small screens
function handleResize() {
  const isSmall = window.matchMedia('(max-width: 1023px)').matches
  sideBarState.value = !isSmall
}

onMounted(() => {
  initFlowbite()

  // Load all data
  getSounds().finally(() => {
    loadingSounds.value = false
    // forget favourites of deleted sounds (only when the list actually loaded)
    if (sounds.value.length) pruneFavorites(sounds.value.map(s => s.id))
  })
  getCategories().finally(() => {
    loadingCategories.value = false
  })
  getSubcategories().finally(() => {
    loadingSubcategories.value = false
  })
  
  filterSounds("")
  handleResize()
  window.addEventListener('resize', handleResize)
  readView()
  window.addEventListener('hashchange', readView)
  window.addEventListener('keydown', onEggKey)
  if (eggWasPending()) eggOpen.value = true
  // live ticker; a shout may change the leaderboard
  disconnectLive = connectLive(ev => { pushEvent(ev); if (ev.source === 'shout') boardChanged() },
    window.EventSource, () => reloadAll(), // an admin withdrew/changed a sound: reload the lists
    {
      onControl: c => { paused.value = !!c.paused },
      onParty: () => partyChanged(),
      onUploads: ev => onUploadsEvent(ev),
      onTicker: t => setTickerLines(t && t.lines),
      onState: up => {
        // back online after a failed load: fetch the lists again
        if (up && (loadFailed.value || liveConnected.value === false)) reloadAll()
        liveConnected.value = up
      },
    })
  loadStatus(axios)
  loadTicker(axios)
  checkParty(axios).then(on => { if (on) refreshPartyNow(axios) })

  
})

onBeforeUnmount(() => {
  window.removeEventListener('resize', handleResize)
  window.removeEventListener('hashchange', readView)
  window.removeEventListener('keydown', onEggKey)
  disconnectLive()
})

// Provide to child components
function activateOnEvent(id, event) {
  filterSoundsBySubCatergorie(id, event)
}

provide('parentFn', activateOnEvent)
</script>
