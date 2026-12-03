<script setup lang="ts">
defineProps<{ logo: string }>()
</script>

<template>
  <img :src="logo" alt="Bakery">
</template>
