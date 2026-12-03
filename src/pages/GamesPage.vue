<script setup lang="ts">
import { FolderOpen, Pencil, Plus, Trash2 } from "lucide-vue-next";
import { onMounted, ref, shallowRef } from "vue";
import { useRouter } from "vue-router";
import ConfirmBox from "../components/ConfirmBox.vue";
import GameDialog from "../components/GameDialog.vue";
import PhoneSetup from "../components/PhoneSetup.vue";
import { errorText, onPc, useBackend } from "../lib/app";
import type { GameInfo } from "../lib/backend";

const b = useBackend();
const router = useRouter();
const games = shallowRef<GameInfo[] | null>(null);
const problem = ref("");
const editing = shallowRef<GameInfo | "new" | null>(null);
const deleting = shallowRef<GameInfo | null>(null);
/** Phone apps by package, to show their names instead. */
const appNames = shallowRef(new Map<string, string>());

async function refresh() {
  try {
    games.value = await b.listGames();
    if (!onPc() && !appNames.value.size) appNames.value = new Map((await b.listApps()).map((a) => [a.app, a.name]));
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
async function remove() {
  const g = deleting.value!;
  deleting.value = null;
  await act(() => b.deleteGame(g.id));
  await refresh();
}
async function saved(id: string) {
  const added = editing.value === "new";
  editing.value = null;
  if (added) router.push(`/game/${id}`);
  else await refresh();
}
const place = (g: GameInfo) => [g.pc && `PC: ${g.pc.exe}`, g.phone && `Phone: ${appNames.value.get(g.phone.app) ?? g.phone.app}`].filter(Boolean).join(" · ") || "No window or app chosen yet";

onMounted(refresh);
</script>

<template>
  <div class="page">
    <PhoneSetup v-if="!onPc()" @changed="refresh" />
    <div class="row">
      <h1 class="grow">Games</h1>
      <button class="icon" title="Open folder" aria-label="Open folder" @click="act(() => b.openFolder())"><FolderOpen /></button>
      <button class="main icon" @click="editing = 'new'" aria-label="Add game" title="Add game"><Plus /></button>
    </div>
    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>

    <div v-if="games && !games.length" class="empty">
      <p>No games yet. Add one, and it gets its own folder for images and scripts.</p>
    </div>
    <ul v-else class="games">
      <li v-for="g in games" :key="g.id" class="card">
        <RouterLink :to="`/game/${g.id}`" class="open">
          <h2>{{ g.name }}</h2>
          <p class="soft anywhere">{{ place(g) }}</p>
          <p class="soft num">{{ g.scripts }} {{ g.scripts === 1 ? "script" : "scripts" }}, {{ g.images }} {{ g.images === 1 ? "image" : "images" }}</p>
          <p v-if="g.problems" class="bad">{{ g.problems }} {{ g.problems === 1 ? "mistake" : "mistakes" }} in the game's files</p>
        </RouterLink>
        <div class="row">
          <button class="icon" title="Edit" aria-label="Edit" @click="editing = g"><Pencil /></button>
          <button class="icon danger" title="Delete" aria-label="Delete" @click="deleting = g"><Trash2 /></button>
        </div>
      </li>
    </ul>

    <GameDialog v-if="editing" :game="editing === 'new' ? null : editing" @close="editing = null" @saved="saved" />
    <ConfirmBox v-if="deleting" title="Delete this game?" :text="`${deleting.name} with its ${deleting.scripts} scripts and ${deleting.images} images moves to the trash folder inside Agent Zero's folder.`" action="Delete" @close="deleting = null" @yes="remove" />
  </div>
</template>

<style scoped>
.games {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(300px, 100%), 1fr));
  gap: 14px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.open {
  display: grid;
  gap: 2px;
  text-decoration: none;
}
.open:hover h2 {
  color: var(--accent);
}
</style>
