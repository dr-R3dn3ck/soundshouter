<script setup>
import { onMounted } from 'vue'
import { initFlowbite } from 'flowbite'

// Initialize components based on data attribute selectors
onMounted(() => {
    initFlowbite();
})

defineProps({
    barState: Boolean
})

defineEmits(["emitShoutEvent"])
</script>

<template>
    <div class="min-h-screen" :class="barState === true ? 'lg:ml-64' : 'lg:ml-16'">
        <div class="max-w-[1280px] mx-auto px-2 sm:px-4 md:px-8 pt-3 md:pt-8 pb-6 md:pb-12">
            <div class="mb-3 md:mb-6 px-1 sm:px-0">
                <slot name="heading"></slot>
            </div>
            <div class="bg-panel border-2 border-line rounded-md md:rounded-lg">
                <table class="w-full text-left text-ink-soft border-separate border-spacing-0">
                    <!-- Sticky Header -->
                    <thead class="sticky top-16 md:top-36 z-20 font-mono text-xs font-bold uppercase tracking-[0.04em] text-ink-muted">
                        <tr>
                            <th scope="col" class="w-96 px-3 md:px-6 py-2.5 md:py-4 bg-panel border-b-2 border-line rounded-tl-md md:rounded-tl-lg">
                                Sound name
                            </th>
                            <th scope="col" class="w-60 px-3 md:px-6 py-2.5 md:py-4 bg-panel border-b-2 border-line max-lg:hidden">
                                Category
                            </th>
                            <th scope="col" class="w-60 px-3 md:px-6 py-2.5 md:py-4 bg-panel border-b-2 border-line max-lg:hidden">
                                Duration
                            </th>
                            <th scope="col" class="w-60 px-3 md:px-6 py-2.5 md:py-4 bg-panel border-b-2 border-line max-lg:hidden">
                                Play Count
                            </th>
                            <th scope="col" class="w-80 px-3 md:px-6 py-2.5 md:py-4 bg-panel border-b-2 border-line rounded-tr-md md:rounded-tr-lg">
                                Action
                            </th>
                        </tr>
                    </thead>

                    <tbody>
                        <slot name="soundelements"></slot>
                    </tbody>
                </table>
            </div>
        </div>
    </div>
</template>
