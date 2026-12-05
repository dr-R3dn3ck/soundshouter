<script setup>
// One song in the party search, an album or an artist: request it, or vote if it is queued.
import PartyCover from './PartyCover.vue'
import { formatTime } from '../js/party.js'

defineProps({
  song: { type: Object, required: true },
  // the queue entry of this song, if it is queued
  queued: { type: Object, default: null },
  playing: { type: Boolean, default: false },
  busy: { type: Boolean, default: false },
  // number in an album
  number: { type: Number, default: 0 },
})
defineEmits(['wish', 'vote'])
</script>

<template>
  <li class="flex items-center gap-3 bg-panel border-2 border-line rounded-md p-2">
    <span v-if="number" class="w-6 text-right font-mono text-sm text-ink-muted shrink-0">{{ number }}</span>
    <PartyCover v-else :track="song" class="size-12 shrink-0" />
    <div class="min-w-0 flex-1">
      <p class="font-bold text-ink truncate">{{ song.title }}</p>
      <p class="text-xs text-ink-soft truncate">{{ song.artist }} · {{ formatTime(song.duration_ms) }}</p>
    </div>
    <span v-if="playing" class="ml-tag ml-tag--cyan shrink-0">LÄUFT</span>
    <button v-else-if="queued" type="button" class="ml-btn ml-btn--ghost ml-btn--sm shrink-0"
      :disabled="queued.voted || busy" @click="$emit('vote', queued)" :aria-label="`${song.title}: voten`">
      {{ queued.voted ? '✓ gevotet' : '▲ Vote' }}</button>
    <button v-else type="button" class="ml-btn ml-btn--primary ml-btn--sm shrink-0" :disabled="busy"
      @click="$emit('wish', song)" :aria-label="`${song.title} wünschen`">+ Wünschen</button>
  </li>
</template>
