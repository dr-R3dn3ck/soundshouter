<script setup>
import { onMounted } from 'vue'
import { initFlowbite } from 'flowbite'
defineProps({
    barState: Boolean
})
defineEmits(["switchSideBarState"])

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
        <div class="h-full overflow-y-auto overflow-x-hidden pb-24" :class="barState ? 'px-3 pt-6' : 'px-2 pt-4'">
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
    </aside>
</template>
