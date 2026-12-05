<script setup>
// Cover of a song: the image of the music service, or a coloured tile with initials.
import { computed, ref, watch } from 'vue'
import { coverColors, initials } from '../js/party.js'

const props = defineProps({ track: { type: Object, default: null } })
const broken = ref(false)
watch(() => props.track?.image_url, () => { broken.value = false })
const colors = computed(() => coverColors(props.track ? props.track.title + props.track.artist : ''))
</script>

<template>
  <img v-if="track && track.image_url && !broken" :src="track.image_url" alt="" loading="lazy" referrerpolicy="no-referrer"
    class="rounded-sm object-cover border-2 border-line" @error="broken = true" />
  <div v-else aria-hidden="true" class="rounded-sm border-2 border-line flex items-center justify-center font-mono font-bold text-on-accent select-none"
    :style="{ background: track ? `linear-gradient(135deg, ${colors[0]}, ${colors[1]})` : 'var(--color-line)' }">
    <span v-if="track">{{ initials(track.title) }}</span><span v-else class="text-ink-muted">♪</span>
  </div>
</template>
