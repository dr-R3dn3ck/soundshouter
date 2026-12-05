<script setup>
// What plays right now, in the sidebar: cover, title, artist, progress. A click opens
// the party. Compact (collapsed sidebar): only the cover.
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { partyNow, progress } from '../js/party.js'
import PartyCover from './PartyCover.vue'

defineProps({ compact: { type: Boolean, default: false } })

const clock = ref(Date.now())
let timer = null
onMounted(() => { timer = setInterval(() => { clock.value = Date.now() }, 1000) })
onBeforeUnmount(() => clearInterval(timer))

const now = computed(() => partyNow.value?.now || null)
const track = computed(() => now.value?.track || null)
const stopped = computed(() => !!partyNow.value?.stopped)
const percent = computed(() => track.value?.duration_ms ? Math.min(100, 100 * progress(now.value, clock.value) / track.value.duration_ms) : 0)
const label = computed(() => stopped.value ? 'Musik gestoppt' : track.value ? (now.value.playing ? 'Läuft gerade' : 'Pausiert') : 'Stille')
</script>

<template>
  <a href="#party" data-testid="now-mini" class="group block rounded-sm border-2 border-line hover:border-cyan no-underline"
    :class="compact ? 'size-11 overflow-hidden' : 'p-2'"
    :title="track ? `${label}: ${track.artist} – ${track.title}` : label"
    :aria-label="track ? `${label}: ${track.artist} – ${track.title}. Zur Party` : `${label}. Zur Party`">
    <PartyCover v-if="compact" :track="track" class="size-full !border-0 !rounded-none" />
    <template v-else>
      <div class="flex items-center gap-2">
        <PartyCover :track="track" class="size-11 shrink-0" />
        <div class="min-w-0">
          <p class="font-mono text-[11px] uppercase tracking-wider" :class="track && now.playing && !stopped ? 'text-cyan' : 'text-ink-muted'">{{ label }}</p>
          <p v-if="track" class="text-sm font-bold text-ink truncate">{{ track.title }}</p>
          <p v-if="track" class="text-xs text-ink-soft truncate">{{ track.artist }}</p>
          <p v-else class="text-xs text-ink-soft">Wünsch dir was</p>
        </div>
      </div>
      <div v-if="track" class="mt-2 h-1 rounded-full bg-line overflow-hidden" aria-hidden="true">
        <div class="h-full bg-magenta transition-[width] duration-1000 ease-linear" :style="{ width: percent + '%' }"></div>
      </div>
    </template>
  </a>
</template>
