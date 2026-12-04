<script setup>
import { onMounted, onUnmounted, defineEmits, ref } from 'vue'
import { initFlowbite } from 'flowbite'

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
defineEmits(["typeEvent"])

// --- Slideshow logic ---
const images = [image1, image2, image3, image4]
const currentImageIndex = ref(0)
let intervalId = null

onMounted(() => {
    intervalId = setInterval(() => {
        currentImageIndex.value = (currentImageIndex.value + 1) % images.length
    }, 5000) // Change image every 5 seconds
})

onUnmounted(() => {
    clearInterval(intervalId)
})
</script>

<template>
  <div class="ml-ticker h-8 box-border hidden md:flex items-center" aria-hidden="true">
    <div class="ml-ticker__track">
      <span>+++ LAUTSPRECHER AN, RECHNER AN +++</span><span>SHOUT VERANTWORTUNGSVOLL +++</span><span>ping lan.party: ttl=1337 +++</span>
      <span>+++ LAUTSPRECHER AN, RECHNER AN +++</span><span>SHOUT VERANTWORTUNGSVOLL +++</span><span>ping lan.party: ttl=1337 +++</span>
    </div>
  </div>
  <nav class="bg-void border-b-2 border-line">
    <div class="max-w-[1280px] min-h-[62px] md:min-h-28 flex flex-wrap items-center justify-between gap-y-2 mx-auto px-3 md:px-8 py-2 md:py-3">
      <a href="#" class="flex items-center gap-3 md:gap-4 no-underline min-w-0">
        <!-- Dynamic image slideshow: line art on a paper disc -->
        <img
          :src="images[currentImageIndex]"
          class="h-10 w-10 md:h-16 md:w-16 shrink-0 rounded-full bg-paper p-0.5 md:p-1 shadow-[3px_3px_0_var(--color-magenta-hot)] md:shadow-[4px_4px_0_var(--color-magenta-hot)] transition-opacity duration-500"
          alt="Soundshouter Icon"
        />
        <span class="flex flex-col gap-1">
          <span class="ml-logo whitespace-nowrap text-[19px] md:text-[26px]">Sound<b>shout</b>er<i>.</i></span>
          <span class="hidden md:block font-mono text-xs text-ink-muted">// soundboard für die LAN</span>
        </span>
      </a>

      <div class="flex items-center gap-2 md:order-2">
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

        <div class="relative hidden md:block w-72">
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
            placeholder="Sound suchen …"
            v-model="filter"
            @input="$emit('typeEvent', filter)"
          />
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

      <div class="items-center justify-between hidden w-full md:flex md:w-auto md:order-1" id="navbar-search">
        <div class="relative md:hidden">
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
            placeholder="Sound suchen …"
            v-model="filter"
            @input="$emit('typeEvent', filter)"
          />
        </div>

        <ul
          class="flex flex-col gap-1 p-1 md:p-0 mt-2 md:mt-0 font-medium bg-panel border-2 border-line rounded-md md:flex-row md:bg-transparent md:border-0">
          <li>
            <a href="#"
              class="block px-3 py-2 rounded-sm text-[15px] text-magenta no-underline hover:bg-magenta hover:text-on-accent"
              aria-current="page">Shouter</a>
          </li>
        </ul>
      </div>
    </div>
  </nav>
</template>
