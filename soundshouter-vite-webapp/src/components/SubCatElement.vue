<script setup>
import { inject } from 'vue'

const parentFn = inject('parentFn');

defineProps({
  id: Number,
  subcat: String,
})
</script>

<template>
  <li @click="parentFn(id, $event)"
    class="ml-tag ml-tag--cyan cursor-pointer select-none transition-colors hover:bg-magenta hover:text-on-accent">{{ subcat }}</li>
</template>
