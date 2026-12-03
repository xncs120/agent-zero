<script setup lang="ts">
import { toRef } from "vue";
import { useThumb } from "../lib/thumbs";

const props = defineProps<{ game: string; name: string }>();
const url = useThumb(toRef(props, "game"), toRef(props, "name"));
</script>

<template>
  <img v-if="url" :src="url" alt="" draggable="false" />
  <span v-else class="none" aria-hidden="true" />
</template>

<style scoped>
img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  border-radius: 3px;
}
.none {
  display: block;
  width: 24px;
  height: 16px;
  border-radius: 3px;
  background: var(--line);
}
</style>
