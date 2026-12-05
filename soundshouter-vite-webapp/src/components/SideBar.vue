<script setup>
import { onMounted } from 'vue'
import NowPlayingMini from './NowPlayingMini.vue'
import { initFlowbite } from 'flowbite'
defineProps({
    barState: Boolean,
    // signed in as admin: show the settings button
    admin: Boolean,
    // uploads waiting for approval (badge on the settings button)
    pending: { type: Number, default: 0 },
    // party mode is on: show what plays
    party: Boolean,
})
defineEmits(["switchSideBarState", "settings"])

// initialize components based on data attribute selectors
onMounted(() => {
    initFlowbite();
})
</script>

<template>
    <!-- desktop (lg+): open = icon + name, collapsed = narrow icon rail.
         Phones/tablets use the category bar in the footer instead. -->
    <aside id="logo-sidebar"
        class="max-lg:hidden fixed top-36 bottom-0 left-0 z-40 bg-panel border-r-2 border-line transition-[width] duration-150"
        :class="barState === true ? 'w-64 translate-x-0' : 'w-16 is-rail'" aria-label="Sidebar">
        <div class="h-full flex flex-col">
        <div class="flex-1 min-h-0 overflow-y-auto overflow-x-hidden pb-4" :class="barState ? 'px-3 pt-6' : 'px-2 pt-4'">
            <div class="flex items-center mb-4" :class="barState ? 'justify-between ps-3' : 'justify-center'">
                <p v-if="barState" class="ml-label">01 // KATEGORIEN</p>
                <button @click="$emit('switchSideBarState')" type="button"
                    class="inline-flex items-center justify-center size-11 shrink-0 rounded-sm border-2 border-line-strong text-ink transition-[box-shadow,border-color] hover:border-cyan hover:shadow-[4px_4px_0_var(--color-cyan)]"
                    :aria-label="barState ? 'Kategorien einklappen' : 'Kategorien ausklappen'"
                    :title="barState ? 'Einklappen' : 'Ausklappen'" :aria-expanded="barState ? 'true' : 'false'">
                    <svg xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24" stroke-width="1.75"
                        stroke="currentColor" class="size-5 transition-transform" :class="barState ? '' : 'rotate-180'" aria-hidden="true">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M15 6l-6 6 6 6" />
                    </svg>
                </button>
            </div>
            <ul class="space-y-1 font-medium">
                <slot name="element"></slot>
            </ul>

        </div>
            <!-- always at the bottom: what plays, and the admin controls -->
            <div v-if="party || admin" class="shrink-0 border-t-2 border-line flex flex-col gap-2"
                :class="barState ? 'p-3' : 'p-2 items-center'" data-testid="sidebar-bottom">
                <NowPlayingMini v-if="party" :compact="!barState" />
            <button v-if="admin" type="button" @click="$emit('settings')" data-testid="settings-button"
                class="relative flex items-center gap-3 rounded-sm border-2 border-line-strong text-ink hover:border-cyan hover:shadow-[4px_4px_0_var(--color-cyan)] transition-[box-shadow,border-color]"
                :class="barState ? 'w-full px-3 py-2' : 'justify-center size-11 px-0'"
                aria-label="Admin-Steuerung öffnen" title="Steuerung: Pause, Musik, Mischpult">
                <svg class="size-5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0" />
                    <circle cx="16" cy="6" r="2" /><circle cx="10" cy="12" r="2" /><circle cx="18" cy="18" r="2" />
                </svg>
                <span v-if="barState" class="font-medium">Steuerung</span>
                <span v-if="pending" data-testid="settings-badge"
                    class="absolute -top-2 -right-2 min-w-5 h-5 px-1 rounded-full bg-malz text-on-accent font-mono text-xs font-bold flex items-center justify-center">{{ pending }}</span>
            </button>
            </div>
        </div>
    </aside>
</template>
