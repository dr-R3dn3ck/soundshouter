<script setup>
import { computed } from 'vue'
import { ICONS, PIXEL_HEART, iconFor, monogram, monogramColor } from '../js/categoryIcons.js'

const props = defineProps({
    name: String,
})

const icon = computed(() => iconFor(props.name))
const badgeClass = computed(() => ({
    magenta: 'bg-tint-magenta text-magenta',
    cyan: 'bg-tint-cyan text-cyan',
    paper: 'bg-paper text-paper-ink',
}[monogramColor(props.name)]))
</script>

<template>
    <svg v-if="icon === 'heart'" class="size-6 shrink-0 p-0.5" data-icon="heart" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 7 6"
        fill="currentColor" shape-rendering="crispEdges" aria-hidden="true">
        <path :d="PIXEL_HEART" />
    </svg>
    <svg v-else-if="icon" class="size-6 shrink-0" :data-icon="icon" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"
        fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path :d="ICONS[icon]" />
    </svg>
    <span v-else class="inline-flex items-center justify-center size-6 shrink-0 rounded-xs font-mono text-[10px] font-bold leading-none"
        :class="badgeClass" data-icon="monogram" aria-hidden="true">{{ monogram(name) }}</span>
</template>
