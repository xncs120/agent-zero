<script setup lang="ts">
import { Camera, Pencil, RefreshCw, Search, Trash2 } from "lucide-vue-next";
import { computed, onMounted, ref, shallowRef } from "vue";
import CaptureDialog from "../components/CaptureDialog.vue";
import ConfirmBox from "../components/ConfirmBox.vue";
import ImageStage, { type Mark } from "../components/ImageStage.vue";
import ModalBox from "../components/ModalBox.vue";
import PlaceDialog, { type PlaceKind } from "../components/PlaceDialog.vue";
import ThumbImage from "../components/ThumbImage.vue";
import { errorText, onPc, useBackend } from "../lib/app";
import type { FindNow, ImageEntry, Renamed } from "../lib/backend";
import { type Place, type PlaceEntry, imageLooks, placeText, places, removePlace, setImageArea } from "../lib/gameDoc";
import { usePicture } from "../lib/picture";
import { forgetThumb } from "../lib/thumbs";

const props = defineProps<{ game: string }>();
const b = useBackend();
const images = shallowRef<ImageEntry[]>([]);
const points = shallowRef<PlaceEntry[]>([]);
const areas = shallowRef<PlaceEntry[]>([]);
const looks = shallowRef<Record<string, Place | string>>({});
const problem = ref("");
const note = ref("");
/** Making something from the screen, or picking one again. */
const capturing = shallowRef<{ kinds: PlaceKind[]; name: string; replace: boolean } | null>(null);
const editing = shallowRef<{ kind: PlaceKind; name: string } | null>(null);
const deleting = shallowRef<{ kind: "image" | "points" | "areas"; name: string } | null>(null);
const found = shallowRef<{ name: string; result: FindNow } | null>(null);
const finding = ref("");
const picture = usePicture();

const GROUPS = computed(
  () =>
    [
      ["point", "points", points.value, "Points", "None yet. A point is a spot to tap that is always in the same place."],
      ["area", "areas", areas.value, "Areas", "None yet. An area is a part of the screen, for looking only there or waiting until it stops moving."],
    ] as const,
);
const taken = computed(() => [...images.value.map((i) => i.name), ...points.value.map((p) => p.name), ...areas.value.map((p) => p.name)]);
const edited = computed(() => {
  const e = editing.value;
  if (!e || e.kind === "image") return null;
  return (e.kind === "point" ? points.value : areas.value).find((p) => p.name === e.name) ?? null;
});

const percent = (v: number) => `${Math.round(v * 100)}%`;
const best = computed(() => found.value?.result.places[0] ?? null);
const sure = computed(() => best.value !== null && best.value.score >= found.value!.result.minScore && best.value.colour >= found.value!.result.minColour);
const marks = computed<Mark[]>(() => (found.value?.result.places ?? []).map((p, i) => ({ rect: p.rect, kind: i === 0 && sure.value ? "good" : "bad" })));
const twin = computed(() => {
  const p = found.value?.result.places;
  return p && p.length > 1 && p[1].score + p[1].colour > p[0].score + p[0].colour - 0.06;
});

function lookText(name: string): string {
  const l = looks.value[name];
  return typeof l === "string" ? `in ${l}` : l ? "near its place" : "anywhere";
}
const placeLine = (p: PlaceEntry) => (p.count ? `List of ${p.count}` : p.place ? placeText(p.place) : "");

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
    looks.value = imageLooks(text);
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
async function saved(name: string, renamed: Renamed | null) {
  const e = editing.value!;
  editing.value = null;
  note.value = "";
  if (e.kind === "image" && name !== e.name) {
    forgetThumb(props.game, e.name);
    forgetThumb(props.game, name);
  }
  if (renamed?.skipped.length) {
    const list = renamed.skipped.join(", ");
    note.value = `${list} can't be read, so ${renamed.skipped.length === 1 ? "it still uses" : "they still use"} the name ${e.name}. Fix the YAML there and change the name by hand.`;
  }
  await refresh();
}
function pickAgain() {
  const e = editing.value!;
  editing.value = null;
  capturing.value = { kinds: [e.kind], name: e.name, replace: true };
}
onMounted(refresh);
</script>

<template>
  <div class="page">
    <div class="row">
      <h1 class="grow">Images, points and areas</h1>
      <button class="main icon" aria-label="New from the screen" title="New from the screen" @click="capturing = { kinds: ['image', 'point', 'area'], name: '', replace: false }"><Camera /></button>
    </div>
    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
    <p v-if="note" class="note" role="status">{{ note }}</p>

    <h2>Images</h2>
    <p v-if="!images.length" class="soft">None yet. Images tell a script what is on screen and where to tap.</p>
    <ul v-else class="grid">
      <li v-for="i in images" :key="i.name" class="card">
        <div class="pic"><ThumbImage :game="game" :name="i.name" /></div>
        <p class="cut mono">{{ i.name }}</p>
        <p class="soft num cut">{{ i.width }} × {{ i.height }}, {{ lookText(i.name) }}</p>
        <div class="row">
          <button v-if="onPc()" :disabled="finding !== ''" class="icon" :title="finding === i.name ? 'Looking…' : 'Find now'" aria-label="Find now" @click="find(i.name)"><Search /></button>
          <button class="icon" title="Replace" aria-label="Replace" @click="capturing = { kinds: ['image'], name: i.name, replace: true }"><RefreshCw /></button>
          <button class="icon" title="Edit" :aria-label="`Edit ${i.name}`" @click="editing = { kind: 'image', name: i.name }"><Pencil /></button>
          <button class="icon danger" title="Delete" :aria-label="`Delete ${i.name}`" @click="deleting = { kind: 'image', name: i.name }"><Trash2 /></button>
        </div>
      </li>
    </ul>

    <template v-for="[kind, section, list, title, empty] in GROUPS" :key="kind">
      <h2>{{ title }}</h2>
      <p v-if="!list.length" class="soft">{{ empty }}</p>
      <ul v-else class="grid">
        <li v-for="p in list" :key="p.name" class="card">
          <p class="cut mono">{{ p.name }}</p>
          <p class="soft num cut">{{ placeLine(p) }}</p>
          <div class="row">
            <button class="icon" title="Edit" :aria-label="`Edit ${p.name}`" @click="editing = { kind, name: p.name }"><Pencil /></button>
            <button class="icon danger" title="Delete" :aria-label="`Delete ${p.name}`" @click="deleting = { kind: section, name: p.name }"><Trash2 /></button>
          </div>
        </li>
      </ul>
    </template>

    <CaptureDialog v-if="capturing" :game="game" :kinds="capturing.kinds" :name="capturing.name" :replace="capturing.replace" @close="capturing = null" @saved="(capturing = null), refresh()" />
    <PlaceDialog
      v-if="editing"
      :game="game"
      :kind="editing.kind"
      :name="editing.name"
      :taken="taken"
      :place="edited?.place ?? null"
      :count="edited?.count ?? 0"
      :look="looks[editing.name]"
      :areas="areas.filter((a) => !a.count).map((a) => a.name)"
      @close="editing = null"
      @saved="saved"
      @capture="pickAgain"
    />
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
h2 {
  margin-top: 6px;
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
.stage {
  height: min(62dvh, 640px);
}
</style>
