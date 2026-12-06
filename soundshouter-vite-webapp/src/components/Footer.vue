<script setup>
import { onMounted } from 'vue'
import { initFlowbite } from 'flowbite'
import SubCatElement from './SubCatElement.vue';
import { REPO_URL } from '../js/links.js'

// initialize components based on data attribute selectors
onMounted(() => {
    initFlowbite();
})
defineProps({
    subCatProps: Object
})
</script>

<template>
    <div class="w-full max-w-[1280px] mx-auto px-3 md:px-8 py-2 md:py-5 flex flex-col gap-2 md:gap-3 empty:hidden md:flex-row md:items-center md:justify-between">
        <span class="font-mono text-xs text-ink-muted max-md:hidden">
            // Soundshouter WebUI. Crafted for LANs by Max ·
            <a :href="REPO_URL" target="_blank" rel="noopener noreferrer" data-testid="repo-link"
                class="text-cyan underline underline-offset-4 hover:text-ink focus-visible:outline-2 focus-visible:outline-cyan focus-visible:outline-offset-2 rounded-xs">// quellcode auf github</a>
        </span>
        <ul v-if="subCatProps && subCatProps.length" class="flex flex-wrap items-center gap-2" aria-label="Unterkategorien">
            <SubCatElement v-for="sub in subCatProps" :key="sub.id" :id="sub.id" :subcat="sub.name">
            </SubCatElement>
        </ul>
    </div>
</template>
