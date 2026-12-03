<script setup lang="ts">
import { Camera, RefreshCw, Scan, Search, Trash2 } from "lucide-vue-next";
import { computed, onMounted, ref, shallowRef } from "vue";
import CaptureDialog from "../components/CaptureDialog.vue";
import ConfirmBox from "../components/ConfirmBox.vue";
import ImageStage, { type Mark } from "../components/ImageStage.vue";
import ModalBox from "../components/ModalBox.vue";
import ThumbImage from "../components/ThumbImage.vue";
import { errorText, onPc, useBackend } from "../lib/app";
import type { FindNow, ImageEntry } from "../lib/backend";
import { type PlaceEntry, places, removePlace, setImageArea } from "../lib/gameDoc";
import { usePicture } from "../lib/picture";
import { forgetThumb } from "../lib/thumbs";

const props = defineProps<{ game: string }>();
const b = useBackend();
const images = shallowRef<ImageEntry[]>([]);
const points = shallowRef<PlaceEntry[]>([]);
const areas = shallowRef<PlaceEntry[]>([]);
const problem = ref("");
const making = ref<"" | "new" | string>("");
const deleting = shallowRef<{ kind: "image" | "points" | "areas"; name: string } | null>(null);
const found = shallowRef<{ name: string; result: FindNow } | null>(null);
const finding = ref("");
const picture = usePicture();

const percent = (v: number) => `${Math.round(v * 100)}%`;
const best = computed(() => found.value?.result.places[0] ?? null);
const sure = computed(() => best.value !== null && best.value.score >= found.value!.result.minScore && best.value.colour >= found.value!.result.minColour);
const marks = computed<Mark[]>(() => (found.value?.result.places ?? []).map((p, i) => ({ rect: p.rect, kind: i === 0 && sure.value ? "good" : "bad" })));
const twin = computed(() => {
  const p = found.value?.result.places;
  return p && p.length > 1 && p[1].score + p[1].colour > p[0].score + p[0].colour - 0.06;
});

async function act(work: () => Promise<unknown>) {
  problem.value = "";
  try {
    await work();
  } catch (e) {
    problem.value = errorText(e);
  }
}
async function refresh() {
  await act(async () => {
    images.value = await b.listImages(props.game);
    const { text } = await b.readFile(props.game, "game.yaml");
    points.value = places(text, "points");
    areas.value = places(text, "areas");
  });
}
async function editGameFile(f: (text: string) => string) {
  const g = await b.readFile(props.game, "game.yaml");
  const t = f(g.text);
  if (t !== g.text) await b.writeFile(props.game, "game.yaml", t, g.version);
}
async function remove() {
  const d = deleting.value!;
  deleting.value = null;
  await act(async () => {
    if (d.kind === "image") {
      await b.deleteImage(props.game, d.name);
      await editGameFile((t) => setImageArea(t, d.name, null));
      forgetThumb(props.game, d.name);
    } else await editGameFile((t) => removePlace(t, d.kind as "points" | "areas", d.name));
  });
  await refresh();
}
async function find(name: string) {
  finding.value = name;
  await act(async () => {
    const result = await b.findNow(props.game, name);
    await picture.load(b.readShot(props.game, result.shot.name));
    found.value = { name, result };
  });
  finding.value = "";
}
async function anywhere(i: ImageEntry) {
  await act(() => editGameFile((t) => setImageArea(t, i.name, null)));
  await refresh();
}
onMounted(refresh);
</script>

<template>
  <div class="page">
    <div class="row">
      <h1 class="grow">Images, points and areas</h1>
      <button class="main icon" @click="making = 'new'" aria-label="New from the screen" title="New from the screen"><Camera /></button>
    </div>
    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>

    <div v-if="!images.length" class="empty"><p>No images yet. Images tell a script what is on screen and where to tap.</p></div>
    <ul v-else class="grid">
      <li v-for="i in images" :key="i.name" class="card">
        <div class="pic"><ThumbImage :game="game" :name="i.name" /></div>
        <p class="cut mono">{{ i.name }}</p>
        <p class="soft num">{{ i.width }} × {{ i.height }}, {{ i.near ? "near its place" : "anywhere" }}</p>
        <div class="row">
          <button v-if="onPc()" :disabled="finding !== ''" class="icon" :title="finding === i.name ? 'Looking…' : 'Find now'" aria-label="Find now" @click="find(i.name)"><Search /></button>
          <button @click="making = i.name" aria-label="Replace" title="Replace" class="icon"><RefreshCw /></button>
          <button v-if="i.near" title="Look on the whole screen" @click="anywhere(i)" aria-label="Look anywhere" class="icon"><Scan /></button>
          <button class="icon danger" title="Delete" aria-label="Delete" @click="deleting = { kind: 'image', name: i.name }"><Trash2 /></button>
        </div>
      </li>
    </ul>

    <section v-for="[kind, list, title] in [['points', points, 'Points'], ['areas', areas, 'Areas']] as const" :key="kind" class="card">
      <h2>{{ title }}</h2>
      <p v-if="!list.length" class="soft">None yet.</p>
      <div class="row">
        <span v-for="p in list" :key="p.name" class="chip mono">
          {{ p.name }}<span v-if="p.count" class="soft">{{ p.count }} in a list</span>
          <button class="plain icon danger" title="Delete" :aria-label="`Delete ${p.name}`" @click="deleting = { kind, name: p.name }"><Trash2 /></button>
        </span>
      </div>
    </section>

    <CaptureDialog v-if="making" :game="game" :kinds="making === 'new' ? ['image', 'point', 'area'] : ['image']" :name="making === 'new' ? '' : making" @close="making = ''" @saved="(making = ''), refresh()" />
    <ConfirmBox v-if="deleting" title="Delete this?" :text="`${deleting.name} is removed. Scripts that use it will show a mistake.`" action="Delete" @close="deleting = null" @yes="remove" />
    <ModalBox v-if="found" :title="`Find ${found.name}`" wide @close="found = null">
      <p v-if="!best" class="bad">Nothing on the screen looks like it.</p>
      <template v-else>
        <p :class="sure ? 'good' : 'warn'" class="num">
          <b>{{ sure ? "Found." : "Not sure, so a script would not tap it." }}</b> Pattern {{ percent(best.score) }} (needs {{ percent(found.result.minScore) }}), colour {{ percent(best.colour) }} (needs
          {{ percent(found.result.minColour) }}). Took {{ Math.round(found.result.ms) }} ms.
        </p>
        <p v-if="twin" class="warn">Another place looks almost the same. Use a bigger box with more detail.</p>
      </template>
      <ImageStage class="stage" :src="picture.url.value" :width="picture.width.value" :height="picture.height.value" :marks="marks" />
    </ModalBox>
  </div>
</template>

<style scoped>
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(250px, 100%), 1fr));
  gap: 12px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.grid .card {
  gap: 6px;
}
.pic {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 92px;
  padding: 6px;
  overflow: hidden;
  border-radius: 8px;
  background: var(--stage);
}
.pic :deep(img) {
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.row button {
  min-height: 34px;
  padding: 2px 10px;
}
.chip {
  display: inline-flex;
  gap: 8px;
  align-items: center;
  padding-left: 12px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--sunk);
}
.stage {
  height: min(62dvh, 640px);
}
</style>
