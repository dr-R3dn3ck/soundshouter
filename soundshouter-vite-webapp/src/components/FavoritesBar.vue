<script setup>
// Favourites on the start page: one tap plays the sound.
defineProps({
    sounds: Array, // favourite sounds (already resolved from ids)
})
defineEmits(['shout'])
</script>

<template>
    <section v-if="sounds && sounds.length" aria-labelledby="favorites-title" class="mb-4 md:mb-8">
        <h2 id="favorites-title" class="ml-label max-md:text-xs mb-2 md:mb-3">01 // FAVORITEN</h2>
        <ul class="flex gap-2 md:gap-3 max-md:overflow-x-auto max-md:pb-1 md:flex-wrap" aria-label="Favoriten">
            <li v-for="sound in sounds" :key="sound.id" class="shrink-0">
                <button type="button" @click="$emit('shout', sound.id, $event)"
                    :aria-label="`SHOUT ${sound.name}`"
                    class="ml-btn ml-btn--ghost ml-btn--sm max-md:min-h-11 max-md:px-3 max-md:text-sm gap-2">
                    <svg class="w-4 h-[14px] text-magenta" viewBox="0 0 7 6" fill="currentColor" shape-rendering="crispEdges" aria-hidden="true">
                        <path d="M1 0h2v1h1V0h2v1h1v2h-1v1h-1v1h-1v1h-1v-1h-1v-1h-1v-1H0V1h1z" />
                    </svg>
                    <span class="max-w-48 truncate">{{ sound.name }}</span>
                </button>
            </li>
        </ul>
    </section>
</template>
