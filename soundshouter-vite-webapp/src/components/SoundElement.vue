<script setup>
import { ref, computed, watch, onBeforeUnmount } from 'vue'
import { failedShout } from '../js/status.js'
import { favorites, toggleFavorite } from '../js/favorites.js'
import { PIXEL_HEART } from '../js/categoryIcons.js'

const props = defineProps({
    id: Number,
    name: String,
    duration: Number,
    play_count: Number,
    category_id: Number,
    category: String,
    subcategory_id: Number
})

const emit = defineEmits(["emitShoutEvent"])

// short reward feedback after SHOUT (malz is reserved for rewards): a megaphone flies
// up out of the button and disappears; it sits on top, so the table does not move
const shouted = ref(false)
const flight = ref(0) // a new megaphone for every click
let timer = null

function shout(event) {
    emit('emitShoutEvent', props.id, event)
    shouted.value = true
    flight.value++
    clearTimeout(timer)
    timer = setTimeout(() => { shouted.value = false }, 1000)
}

// the server refused or did not answer: take the reward back (the app shows why)
watch(failedShout, f => {
    if (f && f.id === props.id) {
        clearTimeout(timer)
        shouted.value = false
    }
})

onBeforeUnmount(() => clearTimeout(timer))

const favorite = computed(() => favorites.value.includes(props.id))
</script>

<template>
    <tr class="group transition-colors hover:bg-tint-magenta">
        <th scope="row"
            class="w-full sm:w-96 px-3 md:px-6 py-1.5 md:py-3 border-b border-line group-last:border-b-0 text-[15px] md:text-[17px] font-medium text-ink leading-snug whitespace-normal wrap-break-word">
            {{ name }}
        </th>

        <td class="px-3 md:px-6 py-1.5 md:py-3 border-b border-line group-last:border-b-0 max-lg:hidden">
            <span class="ml-tag ml-tag--cyan">{{ category ?? category_id }}</span>
        </td>
        <td class="px-3 md:px-6 py-1.5 md:py-3 border-b border-line group-last:border-b-0 max-lg:hidden font-mono text-sm text-ink-muted">{{ duration }}</td>
        <td class="px-3 md:px-6 py-1.5 md:py-3 border-b border-line group-last:border-b-0 max-lg:hidden font-mono text-sm text-ink-muted">{{ play_count }}</td>
        <td class="px-3 md:px-6 py-1.5 md:py-3 border-b border-line group-last:border-b-0">
            <div class="flex items-center justify-end md:justify-start gap-1.5 sm:gap-3">
                <span class="lg:hidden max-[379px]:hidden font-mono text-xs text-ink-muted whitespace-nowrap tabular-nums" :aria-label="`${duration} Sekunden, ${play_count} mal gespielt`">{{ duration }}s · {{ play_count }}×</span>
                <button type="button" @click="toggleFavorite(id)"
                    :aria-pressed="favorite ? 'true' : 'false'" :aria-label="`Favorit: ${name}`"
                    :title="favorite ? 'Aus den Favoriten nehmen' : 'Zu den Favoriten'"
                    class="inline-flex items-center justify-center size-11 shrink-0 rounded-sm border-2 transition-colors"
                    :class="favorite ? 'border-magenta bg-tint-magenta text-magenta' : 'border-line-strong text-ink-muted hover:border-magenta hover:text-magenta'">
                    <svg class="w-5 h-[18px]" viewBox="0 0 7 6" shape-rendering="crispEdges" aria-hidden="true"
                        :fill="favorite ? 'currentColor' : 'none'" stroke="currentColor" stroke-width=".6">
                        <path :d="PIXEL_HEART" />
                    </svg>
                </button>
                <span class="relative inline-flex">
                <button @click="shout"
                    class="ml-shout ml-btn ml-btn--primary ml-btn--sm max-md:min-h-11 max-md:px-3 max-md:text-sm">
                    <span>SHOUT</span>
                    <svg class="w-5 h-5" aria-hidden="true" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                        <path fill="currentColor"
                            d="m12 12l7.07 7.07a9.953 9.953 0 0 1-14.14 0C1 15.17 1 8.84 4.93 4.93C8.83 1 15.16 1 19.07 4.93zm7-2a2 2 0 0 0-2 2a2 2 0 0 0 2 2a2 2 0 0 0 2-2a2 2 0 0 0-2-2" />
                    </svg>
                </button>
                <svg v-if="shouted" :key="flight" class="ml-megaphone" data-testid="shout-megaphone" aria-hidden="true"
                    viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="m3 11 15-5v12L3 14v-3z" /><path d="M11.6 16.8a3 3 0 1 1-5.8-1.6" />
                    <path d="M21 9.5v5" />
                </svg>
                </span>
                <span class="sr-only" role="status" aria-live="polite">{{ shouted ? 'Geshoutet' : '' }}</span>
            </div>
        </td>
    </tr>
</template>
