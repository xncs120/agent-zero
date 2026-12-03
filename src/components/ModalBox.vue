<script setup lang="ts">
import { X } from "lucide-vue-next";
import { onMounted, useTemplateRef } from "vue";

defineProps<{ title: string; wide?: boolean }>();
const emit = defineEmits<{ close: [] }>();
const box = useTemplateRef<HTMLDialogElement>("box");

onMounted(() => box.value!.showModal());
</script>

<template>
  <dialog ref="box" :class="{ wide }" :aria-label="title" @cancel.prevent="emit('close')" @mousedown.self="emit('close')">
    <div class="inner">
      <header class="row tight">
        <h2 class="grow">{{ title }}</h2>
        <button class="plain icon" aria-label="Close" @click="emit('close')"><X /></button>
      </header>
      <div class="body"><slot /></div>
      <footer v-if="$slots.actions" class="row"><slot name="actions" /></footer>
    </div>
  </dialog>
</template>

<style scoped>
dialog {
  width: min(520px, calc(100vw - 24px));
  max-height: calc(100dvh - 24px);
  padding: 0;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--panel);
  color: var(--ink);
}
dialog.wide {
  width: min(1180px, calc(100vw - 24px));
}
dialog::backdrop {
  background: #0009;
}
.inner {
  display: flex;
  flex-direction: column;
  max-height: calc(100dvh - 26px);
}
header {
  padding: 12px 12px 4px 18px;
}
.body {
  flex: 1;
  display: grid;
  gap: 12px;
  align-content: start;
  padding: 8px 18px 16px;
  overflow: auto;
}
footer {
  justify-content: flex-end;
  padding: 10px 18px 14px;
  border-top: 1px solid var(--line);
}
</style>
