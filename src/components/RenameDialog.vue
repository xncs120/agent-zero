<script setup lang="ts">
// Changes a script's name and its file name. The parent does the work and may answer with a problem.
import { ref } from "vue";
import ModalBox from "./ModalBox.vue";

const props = defineProps<{ name: string; file: string; problem?: string }>();
const emit = defineEmits<{ close: []; save: [name: string, file: string] }>();

const name = ref(props.name);
const file = ref(props.file.replace(/\.yaml$/, ""));
const bad = (f: string) => (/^[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(f) ? "" : "Use letters, digits, - and _ for the file name.");

function save() {
  if (!name.value.trim() || bad(file.value.trim())) return;
  emit("save", name.value.trim(), `${file.value.trim()}.yaml`);
}
</script>

<template>
  <ModalBox title="Rename script" @close="emit('close')">
    <form class="stack" @submit.prevent="save" @keydown.enter.prevent="save">
      <label class="field"><span>Name</span><input v-model="name" maxlength="80" autofocus /></label>
      <label class="field">
        <span>File name</span>
        <span class="file"><input v-model="file" class="mono grow" maxlength="75" spellcheck="false" autocapitalize="off" /><span class="soft mono">.yaml</span></span>
      </label>
      <p v-if="file.trim() && bad(file.trim())" class="bad">{{ bad(file.trim()) }}</p>
      <p v-else-if="problem" class="bad" role="alert">{{ problem }}</p>
      <p v-else class="soft">Run steps in other scripts that use the old file name are changed to the new one.</p>
    </form>
    <template #actions>
      <button @click="emit('close')">Cancel</button>
      <button class="main" :disabled="!name.trim() || !file.trim() || !!bad(file.trim())" @click="save">Save</button>
    </template>
  </ModalBox>
</template>

<style scoped>
.file {
  display: flex;
  gap: 6px;
  align-items: center;
}
.file input {
  min-width: 0;
}
</style>
