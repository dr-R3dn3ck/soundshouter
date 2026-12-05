<script setup>
import { onMounted, onUnmounted, defineEmits, ref, computed } from 'vue'
import { partyEnabled } from '../js/party.js'
import SearchResults from './SearchResults.vue'
import { initFlowbite } from 'flowbite'
import { createTapCounter } from '../js/treff.js'
import { nick } from '../js/nick.js'
import { REPO_URL } from '../js/links.js'
import { TICKER_FILLER, onLiveEvent, createTickerEngine } from '../js/live.js'

// --- Import images ---
import image1 from '../assets/shouting-gamer.svg'
import image2 from '../assets/screaming-face.svg'
import image3 from '../assets/screaming-gamer.svg'
import image4 from '../assets/shouting-face.svg'

// initialize Flowbite components
onMounted(() => {
    initFlowbite();
})

const filter = ref("")
// one result panel for sounds and music under the search
const resultsOpen = ref(false)
// only one panel exists: under the desktop search (md+) or the phone search
const wideQuery = typeof window !== 'undefined' && window.matchMedia ? window.matchMedia('(min-width: 768px)') : null
const wide = ref(wideQuery ? wideQuery.matches : true)
const onWide = e => { wide.value = e.matches }
const searchBoxDesktop = ref(null)
const searchBoxMobile = ref(null)
// the panel hangs to the left of the box, unless the box sits too far left for that
const alignLeft = ref(false)
function onType() {
    emit('typeEvent', filter.value)
    resultsOpen.value = !!filter.value.trim()
    const box = searchBoxDesktop.value?.getBoundingClientRect?.()
    alignLeft.value = !!box && box.right < 460
}
// a click outside the search closes the panel
function onDocDown(e) {
    if (!resultsOpen.value) return
    const inside = [searchBoxDesktop.value, searchBoxMobile.value].some(b => b && b.contains(e.target))
    if (!inside) resultsOpen.value = false
}

defineProps({
    view: { type: String, default: 'sounds' },
})

const allLinks = [
    { view: 'sounds', href: '#', label: 'Shouter' },
    { view: 'party', href: '#party', label: 'Party', party: true },
    { view: 'upload', href: '#upload', label: 'Hochladen' },
    { view: 'leaderboard', href: '#leaderboard', label: 'Leaderboard' },
    { view: 'keller', href: '#keller', label: 'Kellerkind' },
    { view: 'admin', href: '#admin', label: 'Admin' },
]
// "Party" only when party mode is on
const links = computed(() => allLinks.filter(l => !l.party || partyEnabled.value))
const emit = defineEmits(["typeEvent", "egg", "nick"])

// Live ticker. The fixed texts run as an endless loop that is never touched (so it never
// jumps). Live events run on top, moved by a requestAnimationFrame loop with one shared
// speed that adapts to how many sounds are played (js/live.js, createTickerEngine):
// the newest event is always visible within a second, positions never jump. While
// events run, the loop underneath fades out. Reduced motion: the newest event stands
// still and replaces the previous one.
const STATIC_MS = 4000
const tickerBox = ref(null)
const runs = ref([])               // rendered events {id, text}
const els = new Map()              // id -> element
const engine = createTickerEngine()
let runId = 0
let raf = 0, last = 0
let staticTimer = null
let stopLive = () => {}

function reducedMotion() {
    try { return window.matchMedia('(prefers-reduced-motion: reduce)').matches } catch { return false }
}
const boxWidth = () => (tickerBox.value ? tickerBox.value.clientWidth : 0) || 1024
function drop(ids) {
    if (!ids.length) return
    ids.forEach(id => els.delete(id))
    runs.value = runs.value.filter(r => !ids.includes(r.id))
}
function frame(t) {
    const dt = last ? Math.min(0.1, (t - last) / 1000) : 0
    last = t
    drop(engine.step(dt, boxWidth()))
    for (const it of engine.items) {
        const el = els.get(it.id)
        if (el) el.style.transform = `translateX(${it.x}px)`
    }
    raf = engine.items.length ? requestAnimationFrame(frame) : 0
    if (!raf) last = 0
}
// a new event element is in the DOM: measure it and let it run
function startRun(el, run) {
    if (!el || els.has(run.id)) return
    els.set(run.id, el)
    if (reducedMotion()) {
        el.style.transform = 'translateX(16px)'
        clearTimeout(staticTimer)
        staticTimer = setTimeout(() => drop([run.id]), STATIC_MS)
        return
    }
    const w = boxWidth()
    drop(engine.add(run.id, run.text, el.offsetWidth, w))
    const it = engine.items.find(i => i.id === run.id)
    if (it) el.style.transform = `translateX(${it.x}px)`
    if (!raf && typeof requestAnimationFrame === 'function') raf = requestAnimationFrame(frame)
}
function onEvent(ev) {
    const run = { id: ++runId, text: ev.text }
    // reduced motion: the newest replaces the previous one right away
    runs.value = reducedMotion() ? [run] : [...runs.value, run]
    if (reducedMotion()) [...els.keys()].forEach(id => { if (id !== run.id) els.delete(id) })
}
// easter egg: five presses on the logo within 2.5 s
const logoTaps = createTapCounter(5, 2500)
const eggTaps = ref(0)
function onLogo() {
    const open = logoTaps.press()
    eggTaps.value = open ? 0 : logoTaps.count
    if (open) emit('egg')
}

// --- Slideshow logic ---
const images = [image1, image2, image3, image4]
const currentImageIndex = ref(0)
let intervalId = null

// for tests: the engine and one frame step
defineExpose({ engine, frame })

onMounted(() => {
    stopLive = onLiveEvent(onEvent)
    document.addEventListener('pointerdown', onDocDown)
    wideQuery?.addEventListener?.('change', onWide)
    intervalId = setInterval(() => {
        currentImageIndex.value = (currentImageIndex.value + 1) % images.length
    }, 5000) // Change image every 5 seconds
})

onUnmounted(() => {
    stopLive()
    document.removeEventListener('pointerdown', onDocDown)
    wideQuery?.removeEventListener?.('change', onWide)
    cancelAnimationFrame(raf)
    clearTimeout(staticTimer)
    clearInterval(intervalId)
})
</script>

<template>
  <div ref="tickerBox" class="ml-ticker h-8 box-border hidden md:flex items-center relative" aria-hidden="true" data-testid="ticker">
    <div class="ml-ticker__track" :class="{ 'ml-ticker__track--dim': runs.length }" data-testid="ticker-filler">
      <span v-for="(line, i) in [...TICKER_FILLER, ...TICKER_FILLER]" :key="i">+++ {{ line }}</span>
    </div>
    <span v-for="run in runs" :key="run.id" :data-run="run.id" class="ml-ticker__run"
      :ref="el => startRun(el, run)">+++ {{ run.text }} +++</span>
  </div>
  <nav class="bg-void border-b-2 border-line">
    <div class="max-w-[1440px] min-h-[62px] md:min-h-28 flex flex-wrap xl:flex-nowrap items-center justify-between gap-y-2 xl:gap-x-4 mx-auto px-3 md:px-8 py-2 md:py-3">
      <div class="flex items-center gap-3 md:gap-4 min-w-0">
      <!-- Dynamic image slideshow: line art on a paper disc. Pressing it five times opens the easter egg. -->
      <button type="button" class="ml-egg shrink-0 rounded-full" :class="{ 'ml-egg--warm': eggTaps >= 3 }"
        aria-label="Soundshouter-Logo (fünfmal drücken: Überraschung)" @click="onLogo">
        <img
          :src="images[currentImageIndex]"
          class="h-10 w-10 md:h-16 md:w-16 rounded-full bg-paper p-0.5 md:p-1 shadow-[3px_3px_0_var(--color-magenta-hot)] md:shadow-[4px_4px_0_var(--color-magenta-hot)] transition-opacity duration-500"
          alt=""
        />
      </button>
      <a href="#" class="flex items-center no-underline min-w-0">
        <span class="flex flex-col gap-1">
          <span class="ml-logo whitespace-nowrap text-[19px] md:text-[22px] xl:text-[26px]">Sound<b>shout</b>er<i>.</i></span>
          <span class="hidden md:block font-mono text-xs text-ink-muted">// soundboard für die LAN</span>
        </span>
      </a>
      </div>

      <div class="flex items-center gap-2 md:order-2 xl:min-w-0 xl:flex-1 xl:justify-end">
        <!-- desktop: nickname in the bar; phones: in the menu (keeps the bar in one row) -->
        <button type="button" @click="emit('nick')" :aria-label="`Nickname: ${nick} (ändern)`" data-testid="nick-chip"
          class="hidden md:inline-flex items-center justify-center gap-1.5 h-11 min-w-11 xl:max-w-[10rem] px-2.5 xl:px-3 rounded-full border-2 border-line-strong text-ink hover:border-cyan font-mono text-sm"
          :title="`Du: ${nick}`">
          <!-- narrow desktops: only a person icon (the name is in the tooltip and the label) -->
          <svg class="size-5 text-cyan xl:hidden" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="8" r="4" /><path d="M4 21c0-4.4 3.6-7 8-7s8 2.6 8 7" /></svg>
          <span class="text-ink-muted max-xl:hidden">Du:</span><span class="truncate text-cyan font-bold max-xl:hidden">{{ nick }}</span>
        </button>
        <button type="button" data-collapse-toggle="navbar-search" aria-controls="navbar-search"
          aria-expanded="false"
          class="md:hidden inline-flex items-center justify-center w-11 h-11 shrink-0 rounded-sm border-2 border-line-strong text-ink hover:border-cyan">
          <svg class="w-5 h-5" aria-hidden="true" xmlns="http://www.w3.org/2000/svg" fill="none"
            viewBox="0 0 20 20">
            <path stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
              d="m19 19-4-4m0-7A7 7 0 1 1 1 8a7 7 0 0 1 14 0Z" />
          </svg>
          <span class="sr-only">Search</span>
        </button>

        <div class="relative hidden md:block w-40 xl:w-auto xl:min-w-28 xl:flex-1 xl:max-w-60" ref="searchBoxDesktop">
          <div class="absolute inset-y-0 inset-s-0 flex items-center ps-3 pointer-events-none">
            <svg class="w-4 h-4 text-cyan" aria-hidden="true" xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 20 20">
              <path stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                d="m19 19-4-4m0-7A7 7 0 1 1 1 8a7 7 0 0 1 14 0Z" />
            </svg>
            <span class="sr-only">Search icon</span>
          </div>
          <input
            type="text"
            id="search-navbar"
            class="block w-full h-12 ps-10 pe-3 font-sans text-[15px] text-ink bg-panel border-2 border-line rounded-md transition-colors hover:border-line-strong focus:border-cyan focus:outline-none"
            :placeholder="partyEnabled ? 'Sounds und Musik suchen …' : 'Sound suchen …'"
            v-model="filter" autocomplete="off"
            @input="onType" @focus="resultsOpen = !!filter.trim()" @keydown.esc="resultsOpen = false"
          />
          <SearchResults v-if="resultsOpen && filter.trim() && wide" :query="filter" class="w-[min(440px,90vw)]" :class="alignLeft ? 'left-0' : 'right-0'" @close="resultsOpen = false" />
        </div>

        <button data-collapse-toggle="navbar-search" type="button"
          class="md:hidden inline-flex items-center justify-center w-11 h-11 shrink-0 rounded-sm border-2 border-line-strong text-ink hover:border-cyan"
          aria-controls="navbar-search" aria-expanded="false">
          <span class="sr-only">Open main menu</span>
          <svg class="w-5 h-5" aria-hidden="true" xmlns="http://www.w3.org/2000/svg" fill="none"
            viewBox="0 0 17 14">
            <path stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
              d="M1 1h15M1 7h15M1 13h15" />
          </svg>
        </button>
      </div>

      <div class="items-center justify-between hidden w-full md:flex md:w-auto md:order-1 xl:shrink-0" id="navbar-search">
        <div class="relative md:hidden" ref="searchBoxMobile">
          <div class="absolute inset-y-0 inset-s-0 flex items-center ps-3 pointer-events-none">
            <svg class="w-4 h-4 text-cyan" aria-hidden="true" xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 20 20">
              <path stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                d="m19 19-4-4m0-7A7 7 0 1 1 1 8a7 7 0 0 1 14 0Z" />
            </svg>
          </div>
          <input
            type="text"
            id="search-navbar"
            class="block w-full h-12 ps-10 pe-3 font-sans text-[15px] text-ink bg-panel border-2 border-line rounded-md transition-colors hover:border-line-strong focus:border-cyan focus:outline-none"
            :placeholder="partyEnabled ? 'Sounds und Musik suchen …' : 'Sound suchen …'"
            v-model="filter" autocomplete="off"
            @input="onType" @focus="resultsOpen = !!filter.trim()" @keydown.esc="resultsOpen = false"
          />
          <SearchResults v-if="resultsOpen && filter.trim() && !wide" :query="filter" class="left-0 right-0" @close="resultsOpen = false" />
        </div>

        <ul
          class="flex flex-col gap-1 p-1 md:p-0 mt-2 md:mt-0 font-medium bg-panel border-2 border-line rounded-md md:flex-row md:bg-transparent md:border-0">
          <li class="md:hidden">
            <button type="button" @click="emit('nick')" :aria-label="`Nickname: ${nick} (ändern)`" data-testid="nick-chip-mobile"
              class="w-full text-left px-3 py-2 rounded-sm text-[15px] font-mono hover:bg-magenta hover:text-on-accent">
              Du: <span class="text-cyan font-bold">{{ nick }}</span> <span class="text-ink-muted text-xs">(ändern)</span>
            </button>
          </li>
          <li v-for="link in links" :key="link.view">
            <a :href="link.href" :aria-current="view === link.view ? 'page' : undefined"
              class="block px-3 md:px-2 xl:px-3 py-2 rounded-sm text-[15px] whitespace-nowrap no-underline transition-colors hover:bg-magenta hover:text-on-accent"
              :class="view === link.view ? 'text-magenta' : 'text-ink'">{{ link.label }}</a>
          </li>
          <!-- phones: the footer credit line is hidden there, so the source link lives in the menu -->
          <li class="md:hidden">
            <a :href="REPO_URL" target="_blank" rel="noopener noreferrer" data-testid="repo-link-mobile"
              class="block px-3 py-2 rounded-sm font-mono text-sm text-cyan underline underline-offset-4 hover:bg-magenta hover:text-on-accent">// quellcode auf github</a>
          </li>
        </ul>
      </div>
    </div>
  </nav>
</template>
