<script setup>
import CategoryIcon from './CategoryIcon.vue'

defineProps({
    id: Number,
    name: String,
    active: Boolean,
    // icon rail: only the icon is shown, the name is the tooltip
    compact: Boolean,
})
defineEmits(["clickCatEvent"])
</script>

<template>
    <li>
        <button type="button" @click="$emit('clickCatEvent', id, $event)"
            :aria-pressed="active ? 'true' : 'false'" :aria-label="compact ? name : undefined" :title="name"
            class="flex items-center gap-3 w-full min-h-11 rounded-sm text-left transition-colors"
            :class="[compact ? 'justify-center px-0' : 'px-3 py-2',
                active ? 'bg-magenta text-on-accent' : 'text-ink hover:bg-tint-magenta hover:text-magenta']">
            <CategoryIcon :name="name" />
            <span :class="compact ? 'sr-only' : 'truncate'">{{ name }}</span>
        </button>
    </li>
</template>
