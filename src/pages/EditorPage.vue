<script setup lang="ts">
import { Pencil, Play, Redo2, Undo2 } from "lucide-vue-next";
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, provide, ref, shallowRef, watch } from "vue";
import { onBeforeRouteLeave, useRoute, useRouter } from "vue-router";
import AddStepDialog from "../components/AddStepDialog.vue";
import RenameDialog from "../components/RenameDialog.vue";
import RunDialog from "../components/RunDialog.vue";
import ScriptSettings from "../components/ScriptSettings.vue";
import StepList from "../components/StepList.vue";
import { debounce, errorText, onPc, useBackend } from "../lib/app";
import type { AskInfo, Problem, Vocabulary } from "../lib/backend";
import { EDITOR } from "../lib/editor";
import { useRun } from "../lib/run";
import { type ListRef, ScriptView, type StepView, docText, newStep, openDoc } from "../lib/scriptDoc";

const YamlPane = defineAsyncComponent(() => import("../components/YamlPane.vue"));
const props = defineProps<{ game: string; file: string }>();
const b = useBackend();
const run = useRun();
const route = useRoute();
const router = useRouter();

const text = ref("");
const version = ref("");
const loaded = ref(false);
const words = shallowRef<Vocabulary>({ images: [], points: [], areas: [], scripts: [], steps: [], functions: [] });
const problems = shallowRef<Problem[]>([]);
const problem = ref("");
const saved = ref<"yes" | "no" | "busy">("yes");
/** Another program changed the file meanwhile. */
const conflict = ref(false);
const tab = ref<"steps" | "settings" | "yaml">("steps");
const wanted = ref(0);
const adding = shallowRef<{ list: ListRef; index: number } | null>(null);
const asking = shallowRef<AskInfo[] | null>(null);
const renaming = ref(false);
const renameProblem = ref("");

const view = computed(() => new ScriptView(openDoc(text.value), words.value));
const broken = computed(() => view.value.open.error);
const mine = computed(() => problems.value.filter((p) => p.file === props.file));
const others = computed(() => problems.value.filter((p) => p.file !== props.file));
const errors = computed(() => problems.value.filter((p) => !p.warning).length);
const TOP: ListRef = { kind: "list", path: ["steps"] };
/** The game file is edited here too, as text. */
const isScript = computed(() => props.file !== "game.yaml");
const title = computed(() => (isScript.value ? view.value.name || props.file : "Game file"));

// ---- undo
const past = ref<string[]>([]);
const future = ref<string[]>([]);
function setText(t: string) {
  if (t === text.value) return;
  past.value.push(text.value);
  if (past.value.length > 100) past.value.shift();
  future.value = [];
  text.value = t;
}
function undo() {
  const t = past.value.pop();
  if (t === undefined) return;
  future.value.push(text.value);
  text.value = t;
}
function redo() {
  const t = future.value.pop();
  if (t === undefined) return;
  past.value.push(text.value);
  text.value = t;
}
// Typing in the YAML tab becomes one undo step per pause.
let typing = "";
const typed = debounce(700, () => {
  if (typing !== text.value) past.value.push(typing);
  typing = "";
});
function fromYaml(t: string) {
  if (!typing) typing = text.value;
  future.value = [];
  text.value = t;
  typed();
}

function change(f: (v: ScriptView) => void) {
  const v = new ScriptView(openDoc(text.value), words.value);
  if (v.open.error) return;
  try {
    f(v);
    setText(docText(v.open.doc));
  } catch (e) {
    problem.value = errorText(e);
  }
}

// ---- loading, checking and saving
async function reload() {
  words.value = await b.vocabulary(props.game);
  check.flush();
  await look();
}
async function look() {
  const asked = text.value;
  try {
    const p = await b.checkScript(props.game, props.file, asked);
    if (asked === text.value) problems.value = p;
  } catch (e) {
    problem.value = errorText(e);
  }
}
const check = debounce(250, look);
/** Saves wait for each other: two at once would look like another program's change. */
let storing: Promise<void> = Promise.resolve();
function store(): Promise<void> {
  storing = storing.then(storeNow);
  return storing;
}
let stored = "";
async function storeNow() {
  if (conflict.value || !loaded.value) return;
  const t = text.value;
  if (t === stored) {
    saved.value = "yes";
    return;
  }
  saved.value = "busy";
  try {
    version.value = (await b.writeFile(props.game, props.file, t, version.value)).version;
    stored = t;
    problem.value = "";
    saved.value = t === text.value ? "yes" : "no";
  } catch (e) {
    const msg = errorText(e);
    if (msg.startsWith("CHANGED")) conflict.value = true;
    else problem.value = msg;
    saved.value = "no";
  }
}
const save = debounce(600, store);
watch(text, (t, before) => {
  if (!loaded.value || t === before) return;
  saved.value = "no";
  check();
  save();
});
async function load() {
  loaded.value = false;
  conflict.value = false;
  problem.value = "";
  try {
    const f = await b.readFile(props.game, props.file);
    text.value = stored = f.text;
    version.value = f.version;
    past.value = [];
    future.value = [];
    await reload();
    loaded.value = true;
    saved.value = "yes";
    if (broken.value || !isScript.value) tab.value = "yaml";
    else if (tab.value === "yaml" && !route.query.line) tab.value = "steps";
    aim();
  } catch (e) {
    problem.value = errorText(e);
  }
}
async function keepMine() {
  version.value = (await b.readFile(props.game, props.file)).version;
  conflict.value = false;
  await store();
}
/** Opens the line that the address asks for. */
function aim() {
  const line = Number(route.query.line);
  if (line > 0) {
    tab.value = broken.value || !isScript.value ? "yaml" : "steps";
    // Steps hold several lines: jump to the one that starts at or before it.
    wanted.value = 0;
    setTimeout(() => (wanted.value = line), 50);
  }
}
function show(p: Problem) {
  if (p.file === props.file) {
    tab.value = "yaml";
    wanted.value = 0;
    setTimeout(() => (wanted.value = p.line), 50);
  } else if (p.file.endsWith(".yaml")) router.push(`/game/${props.game}/edit/${p.file}?line=${p.line}`);
}

// ---- renaming
async function rename(name: string, to: string) {
  renameProblem.value = "";
  if (name !== view.value.name) change((v) => v.setTop("name", name));
  typed.flush();
  save.cancel();
  await store();
  if (to !== props.file) {
    try {
      const file = await b.renameScript(props.game, props.file, to);
      renaming.value = false;
      await router.replace(`/game/${props.game}/edit/${file}`);
      return;
    } catch (e) {
      renameProblem.value = errorText(e);
      return;
    }
  }
  renaming.value = false;
}

// ---- running
async function start() {
  save.cancel();
  await store();
  const s = (await b.listScripts(props.game)).find((s) => s.file === props.file);
  if (s?.asks.length) asking.value = s.asks;
  else await run.start(props.game, props.file, {});
}
async function answered(a: Record<string, unknown>) {
  asking.value = null;
  await run.start(props.game, props.file, a);
}
/** Runs one step alone, with the script's questions. */
function tryStep(v: StepView) {
  const doc = openDoc(text.value).doc;
  const node = doc.getIn(v.path, true);
  const alone = openDoc("").doc;
  const part = { name: `Try: ${v.spec?.title ?? v.name}`, ask: doc.toJS()?.ask, steps: [(node as { toJSON(): unknown }).toJSON()] };
  alone.contents = alone.createNode(JSON.parse(JSON.stringify(part))) as never;
  run.start(props.game, props.file, {}, docText(alone));
}

provide(EDITOR, { game: props.game, view, words, problems: mine, change, add: (list, index) => (adding.value = { list, index }), try: onPc() ? tryStep : null, reload, wanted });

function add(name: string) {
  const { list, index } = adding.value!;
  adding.value = null;
  change((v) => v.insert(list, index, newStep(name, words.value)));
}
function keys(e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey)) return;
  const k = e.key.toLowerCase();
  if (k === "s") {
    e.preventDefault();
    save.cancel();
    store();
  } else if (tab.value !== "yaml" && !(e.target as HTMLElement).matches("input, textarea")) {
    if (k === "z" && !e.shiftKey) e.preventDefault(), undo();
    if (k === "y" || (k === "z" && e.shiftKey)) e.preventDefault(), redo();
  }
}
onMounted(() => {
  window.addEventListener("keydown", keys);
  load();
});
onBeforeUnmount(() => window.removeEventListener("keydown", keys));
onBeforeRouteLeave(async () => {
  typed.flush();
  save.cancel();
  await store();
});
watch(() => props.file, load);
watch(() => route.query.line, aim);
</script>

<template>
  <div class="page">
    <div class="row">
      <h1 class="grow cut" :title="isScript ? file : undefined">{{ title }}</h1>
      <button v-if="isScript" class="icon" :disabled="!!broken || conflict" title="Rename" aria-label="Rename" @click="(renaming = true), (renameProblem = '')"><Pencil /></button>
      <span class="soft" aria-live="polite">{{ saved === "yes" ? "Saved" : saved === "busy" ? "Saving…" : "Not saved yet" }}</span>
      <button class="icon" :disabled="!past.length" title="Undo (Ctrl+Z)" aria-label="Undo" @click="undo"><Undo2 /></button>
      <button class="icon" :disabled="!future.length" title="Redo (Ctrl+Y)" aria-label="Redo" @click="redo"><Redo2 /></button>
      <button v-if="isScript" class="main icon" title="Run" aria-label="Run" :disabled="errors > 0 || run.current.value !== null" @click="start"><Play /></button>
    </div>
    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
    <div v-if="conflict" class="note row" role="alert">
      <span class="grow">Another program changed this file while you were editing.</span>
      <button @click="load">Load that version</button>
      <button @click="keepMine">Keep mine</button>
    </div>

    <div class="tabs" role="tablist">
      <button v-for="t in isScript ? (['steps', 'settings', 'yaml'] as const) : (['yaml'] as const)" :key="t" role="tab" :aria-selected="tab === t" @click="tab = t">{{ { steps: "Steps", settings: "Settings", yaml: "YAML" }[t] }}</button>
      <span class="grow" />
      <span v-if="loaded && errors" class="bad num">{{ errors }} {{ errors === 1 ? "mistake" : "mistakes" }}</span>
      <span v-else-if="loaded" class="good">No mistakes</span>
    </div>

    <p v-if="file === 'game.yaml'" class="soft">
      Where the game runs, its points and areas, and rules that are always checked. For popups, add
      <span class="mono">always:</span> with rules like <span class="mono">- see: reconnect</span> and <span class="mono">tap: reconnect</span>.
    </p>
    <template v-if="loaded">
      <p v-if="broken && tab !== 'yaml'" class="note bad">The YAML can't be read (line {{ broken.line }}). Fix it in the YAML tab first.</p>
      <template v-else>
        <StepList v-if="tab === 'steps'" :list="TOP" top />
        <ScriptSettings v-else-if="tab === 'settings'" />
        <YamlPane v-else :text="text" :problems="mine" :line="wanted" @change="fromYaml" />
      </template>
      <ul v-if="problems.length" class="problems">
        <li v-for="(p, i) in [...mine, ...others]" :key="i">
          <button class="plain" :class="p.warning ? 'warn' : 'bad'" @click="show(p)">
            <span class="num place">{{ p.file === file ? "" : `${p.file}, ` }}line {{ p.line }}</span><span>{{ p.message }}</span>
          </button>
        </li>
      </ul>
    </template>

    <AddStepDialog v-if="adding" :words="words" :in-loop="adding.list.path.length > 1" @close="adding = null" @choose="add" />
    <RenameDialog v-if="renaming" :name="view.name || file.replace(/\.yaml$/, '')" :file="file" :problem="renameProblem" @close="renaming = false" @save="rename" />
    <RunDialog v-if="asking" :name="view.name" :asks="asking" :images="words.images" @close="asking = null" @run="answered" />
  </div>
</template>

<style scoped>
.tabs {
  display: flex;
  gap: 4px;
  align-items: center;
  border-bottom: 1px solid var(--line);
}
.tabs button {
  border: 0;
  border-bottom: 3px solid transparent;
  border-radius: 0;
  background: none;
  color: var(--soft);
}
.tabs button[aria-selected="true"] {
  border-bottom-color: var(--accent);
  color: var(--ink);
  font-weight: 600;
}
.problems {
  display: grid;
  margin: 0;
  padding: 6px;
  border: 1px solid var(--line);
  border-radius: var(--radius);
  background: var(--panel);
  list-style: none;
}
.problems button {
  display: grid;
  grid-template-columns: minmax(60px, auto) 1fr;
  gap: 10px;
  width: 100%;
  justify-content: start;
  text-align: left;
}
.place {
  color: var(--soft);
}
</style>
