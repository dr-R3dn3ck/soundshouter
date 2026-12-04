<script setup>
// "Meine Uploads": the uploads of this browser with their status. Approved ones can be
// shouted and favourited right here.
import { onMounted, onBeforeUnmount } from 'vue'
import { myUploads, removeUpload, refreshUploads } from '../js/myUploads.js'
import { shoutNow } from '../js/data.js'
import { isFavorite, toggleFavorite, favorites } from '../js/favorites.js'
import { onLiveEvent } from '../js/live.js'
import { PIXEL_HEART } from '../js/categoryIcons.js'

const LABEL = { pending: 'AUSSTEHEND', approved: 'FREIGEGEBEN', withdrawn: 'ZURÜCKGEZOGEN', rejected: 'ABGELEHNT' }
const fmtDate = iso => { try { return new Date(iso).toLocaleString('de-DE', { dateStyle: 'short', timeStyle: 'short' }) } catch { return '' } }

let timer = null
let stopLive = () => {}
onMounted(() => {
  refreshUploads()
  stopLive = onLiveEvent(() => refreshUploads())
  timer = setInterval(() => { if (myUploads.value.some(u => u.status === 'pending')) refreshUploads() }, 30000)
})
onBeforeUnmount(() => { clearInterval(timer); stopLive() })
</script>

<template>
  <section v-if="myUploads.length" class="mt-10" aria-labelledby="my-uploads-title">
    <p class="ml-label max-md:text-xs">// DEINE</p>
    <h2 id="my-uploads-title" class="ml-display text-[18px] md:text-[26px] mt-1">Meine <span class="text-magenta">Uploads</span></h2>
    <p class="font-mono text-xs text-ink-muted mt-1">Nur in diesem Browser gespeichert (ohne Audio).</p>
    <ul class="mt-4 flex flex-col gap-2" aria-label="Meine Uploads">
      <li v-for="u in myUploads" :key="u.token" :data-my-upload="u.name"
        class="flex flex-wrap items-center gap-x-3 gap-y-2 bg-panel border-2 rounded-md px-3 py-2"
        :class="u.status === 'approved' ? 'border-malz' : 'border-line'">
        <div class="flex-1 min-w-[10rem]">
          <p class="font-bold" :class="u.status === 'rejected' || u.status === 'withdrawn' ? 'text-ink-muted line-through' : 'text-ink'">{{ u.name }}</p>
          <p class="font-mono text-xs text-ink-muted">{{ u.category }}<template v-if="u.subcategory"> &gt; {{ u.subcategory }}</template> · {{ fmtDate(u.at) }}</p>
        </div>
        <span class="ml-tag" data-testid="my-upload-status"
          :class="u.status === 'approved' ? 'ml-tag--malz' : u.status === 'pending' ? 'ml-tag--cyan' : 'text-ink-muted border border-line-strong'">
          {{ LABEL[u.status] || u.status }}
        </span>
        <template v-if="u.status === 'approved' && u.sound_id">
          <button type="button" @click="toggleFavorite(u.sound_id)" :aria-pressed="favorites.includes(u.sound_id) ? 'true' : 'false'"
            :aria-label="`Favorit: ${u.name}`"
            class="inline-flex items-center justify-center size-11 rounded-sm border-2 transition-colors"
            :class="isFavorite(u.sound_id) ? 'border-magenta bg-tint-magenta text-magenta' : 'border-line-strong text-ink-muted hover:border-magenta hover:text-magenta'">
            <svg class="w-5 h-[18px]" viewBox="0 0 7 6" shape-rendering="crispEdges" aria-hidden="true"
              :fill="isFavorite(u.sound_id) ? 'currentColor' : 'none'" stroke="currentColor" stroke-width=".6"><path :d="PIXEL_HEART" /></svg>
          </button>
          <button type="button" class="ml-btn ml-btn--primary ml-btn--sm min-h-11" @click="shoutNow(u.sound_id)" :aria-label="`SHOUT ${u.name}`">SHOUT</button>
        </template>
        <button type="button" @click="removeUpload(u.token)" :aria-label="`${u.name} aus der Liste entfernen`" title="Aus der Liste entfernen"
          class="inline-flex items-center justify-center size-11 rounded-sm border-2 border-line-strong text-ink-muted hover:border-cyan hover:text-ink">
          <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
        </button>
      </li>
    </ul>
  </section>
</template>
