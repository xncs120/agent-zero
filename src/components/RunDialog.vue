<script setup lang="ts">
import { Play } from "lucide-vue-next";
// Asks what a script wants to know, then starts it.
import { computed, reactive, ref } from "vue";
import type { AskInfo } from "../lib/backend";
import { asList, listText } from "../lib/scriptDoc";
import ModalBox from "./ModalBox.vue";

const props = defineProps<{ name: string; asks: AskInfo[]; images: string[] }>();
const emit = defineEmits<{ close: []; run: [answers: Record<string, unknown>] }>();

// Formulas as defaults are left to the script.
const fixed = (v: unknown) => (typeof v === "string" && v.startsWith("=") ? null : v);
const given = reactive<Record<string, string | boolean>>(
  Object.fromEntries(
    props.asks.map((a) => {
      const d = fixed(a.default);
      return [a.name, a.kind === "yesno" ? d === true : Array.isArray(d) ? listText(d) : d === null || d === undefined ? "" : String(d)];
    }),
  ),
);
const tried = ref(false);

function value(a: AskInfo): unknown {
  const v = given[a.name];
  if (typeof v === "boolean") return v;
  if (v.trim() === "") return undefined;
  if (a.kind === "number") return Number(v.replace(",", "."));
  if (a.kind === "list") return asList(v) ?? undefined;
  return v;
}
function mistake(a: AskInfo): string {
  const v = value(a);
  if (v === undefined) return a.optional || a.default !== null ? "" : "Please fill this in.";
  if (a.kind === "number") {
    if (!Number.isFinite(v)) return "This must be a number.";
    if (a.min !== null && (v as number) < a.min) return `At least ${a.min}.`;
    if (a.max !== null && (v as number) > a.max) return `At most ${a.max}.`;
  }
  return "";
}
const fine = computed(() => props.asks.every((a) => !mistake(a)));

function go() {
  tried.value = true;
  if (!fine.value) return;
  emit("run", Object.fromEntries(props.asks.map((a) => [a.name, value(a)]).filter(([, v]) => v !== undefined)));
}
</script>

<template>
  <ModalBox :title="`Run ${name}`" @close="emit('close')">
    <form class="stack" @submit.prevent="go">
      <div v-for="a in asks" :key="a.name">
        <label v-if="a.kind === 'yesno'" class="check"><input v-model="given[a.name]" type="checkbox" /> {{ a.title }}</label>
        <label v-else class="field">
          <span>{{ a.title }}</span>
          <select v-if="a.kind === 'choice'" v-model="given[a.name]">
            <option v-for="o in a.options" :key="o" :value="o">{{ o }}</option>
          </select>
          <select v-else-if="a.kind === 'image'" v-model="given[a.name]">
            <option v-for="i in images" :key="i" :value="i">{{ i }}</option>
          </select>
          <input v-else v-model="given[a.name] as string" :inputmode="a.kind === 'number' ? 'decimal' : 'text'" />
        </label>
        <p v-if="tried && mistake(a)" class="bad">{{ mistake(a) }}</p>
      </div>
      <button type="submit" hidden />
    </form>
    <template #actions>
      <button @click="emit('close')">Cancel</button>
      <button class="main icon" @click="go" aria-label="Run" title="Run"><Play /></button>
    </template>
  </ModalBox>
</template>
