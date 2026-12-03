<script setup lang="ts">
import ModalBox from "./ModalBox.vue";

defineProps<{ title: string; text: string; action: string }>();
const emit = defineEmits<{ yes: []; close: [] }>();
</script>

<template>
  <ModalBox :title="title" @close="emit('close')">
    <p>{{ text }}</p>
    <template #actions>
      <button @click="emit('close')">Cancel</button>
      <button class="danger" @click="emit('yes')">{{ action }}</button>
    </template>
  </ModalBox>
</template>
