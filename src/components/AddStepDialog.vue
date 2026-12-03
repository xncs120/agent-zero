<script setup lang="ts">
import { computed } from "vue";
import type { Vocabulary } from "../lib/backend";
import { GROUPS, colour } from "../lib/editor";
import ModalBox from "./ModalBox.vue";

const props = defineProps<{ words: Vocabulary; inLoop: boolean }>();
const emit = defineEmits<{ close: []; choose: [name: string] }>();
const groups = computed(() =>
  GROUPS.map((g) => ({ name: g, steps: props.words.steps.filter((s) => s.group === g && (s.name !== "break" || props.inLoop)) })).filter((g) => g.steps.length),
);
</script>

<template>
  <ModalBox title="Add a step" wide @close="emit('close')">
    <section v-for="g in groups" :key="g.name" class="stack">
      <h3 :style="{ color: colour(g.name) }">{{ g.name }}</h3>
      <div class="grid">
        <button v-for="s in g.steps" :key="s.name" :style="{ '--tint': colour(g.name) }" @click="emit('choose', s.name)">
          <b>{{ s.title }}</b><span class="soft">{{ s.help }}</span>
        </button>
      </div>
    </section>
  </ModalBox>
</template>

<style scoped>
h3 {
  font-size: 0.92rem;
}
.stack {
  gap: 6px;
}
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(230px, 100%), 1fr));
  gap: 8px;
}
.grid button {
  display: grid;
  gap: 1px;
  justify-content: start;
  align-content: start;
  padding: 8px 12px;
  border-left: 4px solid var(--tint);
  text-align: left;
}
</style>
