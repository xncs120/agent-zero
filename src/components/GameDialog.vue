<script setup lang="ts">
import { RefreshCw } from "lucide-vue-next";
// Adds a game, or changes the name and place of one.
import { computed, onMounted, ref, shallowRef } from "vue";
import { errorText, onPc, useBackend } from "../lib/app";
import type { GameInfo, GameWindow, PhoneApp } from "../lib/backend";
import { editGame, newGame } from "../lib/gameDoc";
import ModalBox from "./ModalBox.vue";

const props = defineProps<{ game: GameInfo | null }>();
const emit = defineEmits<{ close: []; saved: [id: string] }>();
const b = useBackend();

const name = ref(props.game?.name ?? "");
const exe = ref(props.game?.pc?.exe ?? "");
const click = ref(props.game?.pc?.click ?? "normal");
const title = ref(props.game?.pc?.title ?? "");
const app = ref(props.game?.phone?.app ?? "");
const windows = shallowRef<GameWindow[]>([]);
const apps = shallowRef<PhoneApp[]>([]);
const filter = ref("");
const problem = ref("");
const busy = ref(false);

const shownApps = computed(() => {
  const f = filter.value.toLowerCase();
  return apps.value.filter((a) => !f || a.name.toLowerCase().includes(f) || a.app.includes(f)).slice(0, 40);
});

async function refresh() {
  try {
    if (onPc()) windows.value = (await b.listWindows()).filter((w) => w.exe);
    else apps.value = await b.listApps();
  } catch (e) {
    problem.value = errorText(e);
  }
}
onMounted(refresh);

function chooseWindow(w: GameWindow) {
  exe.value = w.exe;
  if (!name.value) name.value = w.title;
}
function chooseApp(a: PhoneApp) {
  app.value = a.app;
  if (!name.value) name.value = a.name;
}
async function save() {
  busy.value = true;
  problem.value = "";
  const targets = {
    pc: exe.value.trim() ? { exe: exe.value.trim(), title: title.value.trim() || null, click: click.value } : null,
    phone: app.value.trim() ? { app: app.value.trim() } : null,
  };
  try {
    let id = props.game?.id;
    if (id) {
      const f = await b.readFile(id, "game.yaml");
      await b.writeFile(id, "game.yaml", editGame(f.text, name.value.trim(), targets), f.version);
    } else id = await b.addGame(name.value.trim(), newGame(name.value.trim(), targets));
    emit("saved", id);
  } catch (e) {
    problem.value = errorText(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <ModalBox :title="game ? 'Edit game' : 'Add a game'" @close="emit('close')">
    <label class="field"><span>Name</span><input v-model="name" maxlength="80" autofocus /></label>

    <template v-if="onPc()">
      <div class="field">
        <span>Game window</span>
        <p v-if="!windows.length" class="soft">Start the game, then press Refresh.</p>
        <ul v-else class="choices">
          <li v-for="w in windows" :key="w.id">
            <button :class="{ on: w.exe === exe }" @click="chooseWindow(w)">
              <span class="cut grow">{{ w.title }}</span><span class="soft">{{ w.exe }}</span>
            </button>
          </li>
        </ul>
      </div>
      <div class="row tight">
        <label class="field grow"><span>Program</span><input v-model="exe" placeholder="Game.exe" spellcheck="false" /></label>
        <button @click="refresh" aria-label="Refresh" title="Refresh" class="icon"><RefreshCw /></button>
      </div>
      <label class="field">
        <span>How to click</span>
        <select v-model="click">
          <option value="normal">Normal: brings the game to the front and moves the mouse</option>
          <option value="background">Background: leaves the mouse alone, but many games ignore it</option>
        </select>
      </label>
      <details :open="!!app">
        <summary class="soft">Also on a phone</summary>
        <label class="field"><span>App</span><input v-model="app" placeholder="com.example.game" spellcheck="false" /></label>
      </details>
    </template>

    <template v-else>
      <label class="field"><span>Game app</span><input v-model="filter" placeholder="Search your apps" /></label>
      <ul class="choices">
        <li v-for="a in shownApps" :key="a.app">
          <button :class="{ on: a.app === app }" @click="chooseApp(a)"><span class="cut grow">{{ a.name }}</span></button>
        </li>
      </ul>
      <p class="soft">{{ app ? `Chosen: ${apps.find((a) => a.app === app)?.name ?? app}` : "Nothing chosen yet." }}</p>
      <details :open="!!exe">
        <summary class="soft">Also on a PC</summary>
        <label class="field"><span>Program</span><input v-model="exe" placeholder="Game.exe" spellcheck="false" /></label>
      </details>
    </template>

    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
    <template #actions>
      <button @click="emit('close')">Cancel</button>
      <button class="main" :disabled="!name.trim() || busy" @click="save">{{ game ? "Save" : "Add game" }}</button>
    </template>
  </ModalBox>
</template>

<style scoped>
.choices {
  display: grid;
  gap: 6px;
  max-height: 190px;
  margin: 0;
  padding: 2px;
  overflow: auto;
  list-style: none;
}
.choices button {
  width: 100%;
  justify-content: flex-start;
  text-align: left;
}
.choices .on {
  border-color: var(--accent);
  box-shadow: inset 0 0 0 1px var(--accent);
}
summary {
  min-height: 30px;
  cursor: pointer;
}
</style>
