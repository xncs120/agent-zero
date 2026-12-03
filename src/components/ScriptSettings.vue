<script setup lang="ts">
import { Plus, X } from "lucide-vue-next";
// The script's name, its questions and its variables.
import { computed, ref } from "vue";
import type { InputKind } from "../lib/backend";
import { useEditor } from "../lib/editor";
import { asName, nameProblem } from "../lib/gameDoc";
import { asList, asValue, listText } from "../lib/scriptDoc";

const ed = useEditor();
const view = computed(() => ed.view.value);
type Entry = Record<string, unknown>;
const asks = computed(() => Object.entries((view.value.top("ask") as Record<string, Entry>) ?? {}));
const KINDS: [InputKind, string][] = [
  ["number", "Number"],
  ["text", "Text"],
  ["yesno", "Yes or no"],
  ["choice", "Choice"],
  ["image", "Image"],
  ["list", "List"],
];
const problem = ref("");

const taken = (n: string) => asks.value.some(([k]) => k === n) || ed.words.value.images.includes(n) || [...ed.words.value.points, ...ed.words.value.areas].some((p) => p.name === n);
function free(base: string): string {
  let n = base;
  for (let i = 2; taken(n); i++) n = `${base}_${i}`;
  return n;
}
const value = (e: Event) => (e.target as HTMLInputElement).value;

function setAsk(name: string, entry: Entry, key: string, v: unknown) {
  const next: Entry = { ...entry, [key]: v };
  if (v === "" || v === undefined || v === null || v === false) delete next[key];
  if (key === "type") {
    delete next.default;
    delete next.options;
    if (v === "choice") next.options = ["a", "b"];
  }
  ed.change((d) => d.setEntry("ask", name, next));
}
function setDefault(name: string, entry: Entry, text: string) {
  if (entry.type === "list") {
    const l = asList(text);
    if (l) setAsk(name, entry, "default", l);
  } else setAsk(name, entry, "default", entry.type === "text" ? text : asValue(text));
}
function rename(section: "ask", from: string, e: Event) {
  const to = asName(value(e));
  problem.value = nameProblem(to) || (to !== from && taken(to) ? `'${to}' is already used.` : "");
  if (to && to !== from && !problem.value) ed.change((d) => d.renameEntry(section, from, to));
  else (e.target as HTMLInputElement).value = from;
}
</script>

<template>
  <div class="stack">
    <div class="row">
      <label class="field grow"><span>Name</span><input :value="view.name" maxlength="80" @change="ed.change((d) => d.setTop('name', value($event)))" /></label>
      <label class="field limit"><span>Longest run (minutes)</span><input :value="view.top('limit') ?? ''" placeholder="180" inputmode="decimal" @change="ed.change((d) => d.setTop('limit', value($event) === '' ? '' : asValue(value($event))))" /></label>
    </div>
    <p v-if="problem" class="bad">{{ problem }}</p>

    <section class="card">
      <h2>Ask before running</h2>
      <p v-if="!asks.length" class="soft">Nothing. Add a question, for example how many runs.</p>
      <div v-for="[name, e] in asks" :key="name" class="entry">
        <label class="field"><span>Variable</span><input class="mono" :value="name" spellcheck="false" autocapitalize="off" @change="rename('ask', name, $event)" /></label>
        <label class="field"><span>Question</span><input :value="e.title ?? ''" :placeholder="name" @change="setAsk(name, e, 'title', value($event))" /></label>
        <label class="field">
          <span>Kind</span>
          <select :value="e.type" @change="setAsk(name, e, 'type', value($event))"><option v-for="[k, t] in KINDS" :key="k" :value="k">{{ t }}</option></select>
        </label>
        <label v-if="e.type === 'yesno'" class="check"><input type="checkbox" :checked="e.default === true" @change="setAsk(name, e, 'default', ($event.target as HTMLInputElement).checked)" /> Yes at first</label>
        <label v-else class="field"><span>At first</span><input :value="Array.isArray(e.default) ? listText(e.default) : (e.default ?? '')" @change="setDefault(name, e, value($event))" /></label>
        <label v-if="e.type === 'choice'" class="field wide"><span>Choices</span><input :value="listText(e.options ?? [])" @change="setAsk(name, e, 'options', asList(value($event)) ?? e.options)" /></label>
        <button class="plain icon danger" :aria-label="`Remove ${name}`" @click="ed.change((d) => d.setEntry('ask', name, undefined))"><X /></button>
      </div>
      <div><button @click="ed.change((d) => d.setEntry('ask', free('runs'), { type: 'number', default: 10, title: 'How many runs?' }))"><Plus />Question</button></div>
    </section>

  </div>
</template>

<style scoped>
.limit {
  flex: 0 0 180px;
}
/* Each setting keeps a usable width; the ones that don't fit move to the next line. */
.entry {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: flex-end;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--line);
}
.entry > .field,
.entry > .check {
  flex: 1 1 140px;
  min-width: 0;
}
.entry > .wide {
  flex-basis: 100%;
}
.entry > button {
  flex: none;
  margin-left: auto;
}
</style>
