<script setup lang="ts">
// Changes a script's name, its file name and its longest run. The parent does the work and may answer with a problem.
import { ref } from "vue";
import ModalBox from "./ModalBox.vue";

const props = defineProps<{ name: string; file: string; limit: string; problem?: string }>();
const emit = defineEmits<{ close: []; save: [name: string, file: string, limit: string] }>();

const name = ref(props.name);
const file = ref(props.file.replace(/\.yaml$/, ""));
const limit = ref(props.limit);
const badFile = (f: string) => (/^[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(f) ? "" : "Use letters, digits, - and _ for the file name.");
const badLimit = (l: string) => (l.trim() === "" || Number(l) > 0 ? "" : "The longest run is a number of minutes above 0.");
const bad = () => badFile(file.value.trim()) || badLimit(limit.value);

function save() {
  if (!name.value.trim() || bad()) return;
  emit("save", name.value.trim(), `${file.value.trim()}.yaml`, limit.value.trim());
}
</script>

<template>
  <ModalBox title="Edit script" @close="emit('close')">
    <form class="stack" @submit.prevent="save" @keydown.enter.prevent="save">
      <label class="field"><span>Name</span><input v-model="name" maxlength="80" autofocus /></label>
      <label class="field">
        <span>File name</span>
        <span class="file"><input v-model="file" class="mono grow" maxlength="75" spellcheck="false" autocapitalize="off" /><span class="soft mono">.yaml</span></span>
      </label>
      <label class="field"><span>Longest run (minutes)</span><input v-model="limit" placeholder="180" inputmode="decimal" /></label>
      <p v-if="file.trim() && bad()" class="bad">{{ bad() }}</p>
      <p v-else-if="problem" class="bad" role="alert">{{ problem }}</p>
      <p v-else class="soft">Run steps in other scripts that use the old file name are changed to the new one. A run that takes longer than the longest run is stopped.</p>
    </form>
    <template #actions>
      <button @click="emit('close')">Cancel</button>
      <button class="main" :disabled="!name.trim() || !file.trim() || !!bad()" @click="save">Save</button>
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
