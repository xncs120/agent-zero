<script setup lang="ts">
import { Copy, FileCode, Image, Pencil, Play, Plus, Trash2 } from "lucide-vue-next";
import { computed, onMounted, ref, shallowRef, watch } from "vue";
import { useRouter } from "vue-router";
import ConfirmBox from "../components/ConfirmBox.vue";
import ModalBox from "../components/ModalBox.vue";
import EditScriptDialog from "../components/EditScriptDialog.vue";
import RunDialog from "../components/RunDialog.vue";
import { errorText, onPc, useBackend, when } from "../lib/app";
import type { GameInfo, ScriptInfo } from "../lib/backend";
import { useRun } from "../lib/run";
import { docText, openDoc } from "../lib/scriptDoc";

const props = defineProps<{ game: string }>();
const b = useBackend();
const router = useRouter();
const run = useRun();

const info = shallowRef<GameInfo | null>(null);
const scripts = shallowRef<ScriptInfo[] | null>(null);
const problem = ref("");
const adding = ref(false);
const newName = ref("");
const asking = shallowRef<ScriptInfo | null>(null);
const deleting = shallowRef<ScriptInfo | null>(null);
/** The script being edited, with its longest run as written. */
const editing = shallowRef<{ script: ScriptInfo; limit: string } | null>(null);
const editProblem = ref("");
const images = shallowRef<string[]>([]);

const busy = computed(() => run.current.value !== null);

async function refresh() {
  try {
    const games = await b.listGames();
    info.value = games.find((g) => g.id === props.game) ?? null;
    if (!info.value) return router.replace("/");
    scripts.value = await b.listScripts(props.game);
  } catch (e) {
    problem.value = errorText(e);
  }
}
async function act(work: () => Promise<unknown>) {
  problem.value = "";
  try {
    await work();
  } catch (e) {
    problem.value = errorText(e);
  }
}

async function add() {
  await act(async () => {
    const name = newName.value.trim();
    const { doc } = openDoc("steps: []\n");
    const text = docText(openDoc(`name: ${JSON.stringify(name)}\n${docText(doc)}`).doc);
    const file = await b.addScript(props.game, name, text);
    adding.value = false;
    router.push(`/game/${props.game}/edit/${file}`);
  });
}
async function duplicate(s: ScriptInfo) {
  await act(async () => {
    const { text } = await b.readFile(props.game, s.file);
    const { doc } = openDoc(text);
    doc.set("name", `${s.name} copy`);
    await b.addScript(props.game, `${s.name} copy`, doc.errors.length ? text : docText(doc));
    await refresh();
  });
}
async function edit(s: ScriptInfo) {
  await act(async () => {
    const { doc } = openDoc((await b.readFile(props.game, s.file)).text);
    const limit = doc.errors.length ? undefined : doc.get("limit");
    editProblem.value = "";
    editing.value = { script: s, limit: limit === undefined || limit === null ? "" : String(limit) };
  });
}
async function saveEdit(name: string, to: string, limit: string) {
  const { script: s, limit: limitBefore } = editing.value!;
  editProblem.value = "";
  try {
    if (name !== s.name || limit !== limitBefore) {
      const f = await b.readFile(props.game, s.file);
      const { doc } = openDoc(f.text);
      if (doc.errors.length) throw "The script's YAML can't be read, so only its file name can be changed. Fix it in the editor first.";
      doc.set("name", name);
      if (limit === "") doc.delete("limit");
      else if (doc.has("limit")) doc.set("limit", Number(limit));
      else {
        // Keep the usual order: name, ask, limit, steps.
        const root = doc.contents as unknown as { items: { key: unknown }[] };
        const at = root.items.findIndex((p) => String((p.key as { value?: unknown })?.value ?? p.key) === "steps");
        root.items.splice(at < 0 ? root.items.length : at, 0, doc.createPair("limit", Number(limit)) as never);
      }
      await b.writeFile(props.game, s.file, docText(doc), f.version);
    }
    if (to !== s.file) await b.renameScript(props.game, s.file, to);
    editing.value = null;
    await refresh();
  } catch (e) {
    editProblem.value = errorText(e);
  }
}
async function remove() {
  const s = deleting.value!;
  deleting.value = null;
  await act(() => b.deleteScript(props.game, s.file));
  await refresh();
}
async function start(s: ScriptInfo) {
  if (s.asks.length) {
    if (s.asks.some((a) => a.kind === "image")) images.value = (await b.vocabulary(props.game)).images;
    asking.value = s;
  } else await run.start(props.game, s.file, {});
}
async function answered(answers: Record<string, unknown>) {
  const s = asking.value!;
  asking.value = null;
  await run.start(props.game, s.file, answers);
}

onMounted(refresh);
watch(() => props.game, refresh);
</script>

<template>
  <div class="page">
    <div class="row">
      <h1 class="grow">{{ info?.name }}</h1>
      <RouterLink class="button" title="Images" aria-label="Images" :to="`/game/${game}/images`"><Image />{{ info?.images ?? 0 }}</RouterLink>
      <RouterLink class="button icon" :to="`/game/${game}/edit/game.yaml`" aria-label="Game file" title="Game file"><FileCode /></RouterLink>
      <button class="main icon" @click="(adding = true), (newName = '')" aria-label="New script" title="New script"><Plus /></button>
    </div>
    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
    <p v-if="info?.problems" class="note bad">
      The game's own files have {{ info.problems }} {{ info.problems === 1 ? "mistake" : "mistakes" }}, so its scripts can't run. Open Game file to see them.
    </p>
    <p v-if="info && onPc() && !info.pc" class="note">No game window is chosen yet, so scripts can't run on this PC. On the Games page, press Edit on this game.</p>
    <p v-if="info && !onPc() && !info.phone" class="note">No game app is chosen yet, so scripts can't run on this phone. On the Games page, press Edit on this game.</p>
    <p v-if="info && !onPc() && info.phone" class="note">Run opens the game and starts the script. Press the red button to stop it. You can also start scripts from the floating button inside the game.</p>

    <div v-if="scripts && !scripts.length" class="empty">
      <p>No scripts yet.</p>
    </div>
    <ul v-else class="scripts">
      <li v-for="s in scripts" :key="s.file" class="card">
        <div class="row tight">
          <RouterLink :to="`/game/${game}/edit/${s.file}`" class="grow name">
            <h2 class="cut">{{ s.name }}</h2>
            <p class="soft cut">
              <span v-if="s.problems" class="bad">{{ s.problems }} {{ s.problems === 1 ? "mistake" : "mistakes" }}. </span>
              {{ s.file }}, changed {{ when(s.time) }}
            </p>
          </RouterLink>
          <button class="main icon" :disabled="busy || s.problems > 0 || !(onPc() ? info?.pc : info?.phone)" title="Run" aria-label="Run" @click="start(s)"><Play /></button>
        </div>
        <div class="row">
          <button class="icon" title="Edit script" aria-label="Edit script" @click="edit(s)"><Pencil /></button>
          <button class="icon" title="Duplicate" aria-label="Duplicate" @click="duplicate(s)"><Copy /></button>
          <button class="icon danger" title="Delete" aria-label="Delete" @click="deleting = s"><Trash2 /></button>
        </div>
      </li>
    </ul>

    <ModalBox v-if="adding" title="New script" @close="adding = false">
      <form class="stack" @submit.prevent="newName.trim() && add()">
        <label class="field"><span>Name</span><input v-model="newName" maxlength="60" autofocus /></label>
      </form>
      <template #actions>
        <button @click="adding = false">Cancel</button>
        <button class="main" :disabled="!newName.trim()" @click="add">Create</button>
      </template>
    </ModalBox>
    <EditScriptDialog v-if="editing" :name="editing.script.name" :file="editing.script.file" :limit="editing.limit" :problem="editProblem" @close="editing = null" @save="saveEdit" />
    <RunDialog v-if="asking" :name="asking.name" :asks="asking.asks" :images="images" @close="asking = null" @run="answered" />
    <ConfirmBox v-if="deleting" title="Delete this script?" :text="`${deleting.name} moves to the trash folder inside Agent Zero's folder.`" action="Delete" @close="deleting = null" @yes="remove" />
  </div>
</template>

<style scoped>
.scripts {
  display: grid;
  gap: 12px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.name {
  text-decoration: none;
}
.name:hover h2 {
  color: var(--accent);
}
.choice {
  display: grid;
  grid-template-columns: 22px 1fr;
  gap: 8px;
  align-items: start;
}
</style>
