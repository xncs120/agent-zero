<script setup lang="ts">
import { Camera, RefreshCw } from "lucide-vue-next";
// Makes an image, point or area from a screenshot of the game.
import { computed, onMounted, ref, shallowRef, watch } from "vue";
import { errorText, onPc, stamp, useBackend, when } from "../lib/app";
import type { ShotInfo } from "../lib/backend";
import { areaPlace, asName, nameProblem, nearPlace, pointPlace, setImageArea, setPlace } from "../lib/gameDoc";
import type { Rect } from "../lib/geometry";
import { usePicture } from "../lib/picture";
import { forgetThumb } from "../lib/thumbs";
import ImageStage from "./ImageStage.vue";
import ModalBox from "./ModalBox.vue";

type Kind = "image" | "point" | "area";
/** `replace`: picking an existing point or area again, so it replaces the old one unless added to its list. */
const props = defineProps<{ game: string; kinds: Kind[]; name?: string; replace?: boolean }>();
const emit = defineEmits<{ close: []; saved: [name: string] }>();
const b = useBackend();

const kind = ref<Kind>(props.kinds[0]);
const shots = shallowRef<ShotInfo[]>([]);
const shot = ref("");
const picture = usePicture();
const selection = ref<Rect | null>(null);
const name = ref(props.name ?? "");
const near = ref(true);
const append = ref(!props.replace);
const problem = ref("");
const busy = ref(false);
const taken = shallowRef<{ images: string[]; points: string[]; areas: string[] }>({ images: [], points: [], areas: [] });

const TITLES: Record<Kind, string> = { image: "Image", point: "Point", area: "Area" };
const HELP: Record<Kind, string> = {
  image: "Draw a box around something that shows what is going on, such as a button with its text.",
  point: "Tap the exact spot. Good for places that are always there.",
  area: "Draw a box around a part of the screen, such as a card or a number.",
};
const badName = computed(() => nameProblem(name.value));
/** The same kind with this name exists already. */
const same = computed(() => (kind.value === "image" ? taken.value.images : kind.value === "point" ? taken.value.points : taken.value.areas).includes(name.value));
const other = computed(() => !same.value && [...taken.value.images, ...taken.value.points, ...taken.value.areas].includes(name.value));
const ready = computed(() => selection.value !== null && name.value !== "" && !badName.value && !other.value && !busy.value);

async function run(work: () => Promise<void>) {
  busy.value = true;
  problem.value = "";
  try {
    await work();
  } catch (e) {
    problem.value = errorText(e);
  } finally {
    busy.value = false;
  }
}
async function show(n: string) {
  await picture.load(b.readShot(props.game, n));
  shot.value = n;
  selection.value = null;
}
async function refresh() {
  shots.value = (await b.listShots(props.game)).slice(0, 30);
}
const take = () =>
  run(async () => {
    const s = await b.takeShot(props.game, null, stamp());
    await refresh();
    await show(s.name);
  });

onMounted(async () => {
  await run(async () => {
    const v = await b.vocabulary(props.game);
    taken.value = { images: v.images, points: v.points.map((p) => p.name), areas: v.areas.map((p) => p.name) };
    await refresh();
  });
  if (onPc()) await take();
  // The newest screenshot is most likely the wanted one.
  if (!shot.value && shots.value.length) await run(() => show(shots.value[0].name));
});
watch(kind, () => (selection.value = null));

const save = () =>
  run(async () => {
    const r = selection.value!;
    const [work, w, h] = await b.toWork(picture.width.value, picture.height.value, r);
    const f = await b.readFile(props.game, "game.yaml");
    let text = f.text;
    if (kind.value === "image") {
      await b.saveImage(props.game, name.value, shot.value, r);
      text = setImageArea(text, name.value, near.value ? nearPlace(work, w, h) : null);
      forgetThumb(props.game, name.value);
    } else if (kind.value === "point") text = setPlace(text, "points", name.value, pointPlace(work.x, work.y, w, h), same.value && append.value);
    else text = setPlace(text, "areas", name.value, areaPlace(work, w, h), same.value && append.value);
    if (text !== f.text) await b.writeFile(props.game, "game.yaml", text, f.version);
    emit("saved", name.value);
  });
</script>

<template>
  <ModalBox title="From the screen" wide @close="emit('close')">
    <div class="row">
      <div v-if="kinds.length > 1" class="seg" role="radiogroup" aria-label="Kind">
        <button v-for="k in kinds" :key="k" role="radio" :aria-checked="kind === k" @click="kind = k">{{ TITLES[k] }}</button>
      </div>
      <select class="grow" :value="shot" aria-label="Screenshot" @change="run(() => show(($event.target as HTMLSelectElement).value))">
        <option v-if="!shots.length" value="">No screenshots yet</option>
        <option v-for="s in shots" :key="s.name" :value="s.name">{{ when(s.time) }} ({{ s.name.replace(".png", "") }})</option>
      </select>
      <button v-if="onPc()" :disabled="busy" @click="take" aria-label="New screenshot" title="New screenshot" class="icon"><Camera /></button>
      <button v-else @click="run(refresh)" aria-label="Refresh" title="Refresh" class="icon"><RefreshCw /></button>
    </div>
    <p class="soft">{{ HELP[kind] }}<template v-if="!onPc()"> Take screenshots in the game with the floating button.</template></p>
    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>

    <ImageStage v-if="picture.url.value" v-model:selection="selection" class="stage" :src="picture.url.value" :width="picture.width.value" :height="picture.height.value" selectable :point="kind === 'point'" />
    <div v-else class="empty">{{ onPc() ? "Start the game, then press New screenshot." : "Open the game, press the floating button, then Screenshot." }}</div>

    <template #actions>
      <label class="field grow name"><span>Name</span><input v-model="name" class="mono" placeholder="start_button" spellcheck="false" autocapitalize="off" @change="name = asName(name)" /></label>
      <label v-if="kind === 'image'" class="check"><input v-model="near" type="checkbox" /> Look only near this place (faster)</label>
      <label v-else-if="same" class="check"><input v-model="append" type="checkbox" /> Add to the list '{{ name }}'</label>
      <span v-if="badName" class="bad">{{ badName }}</span>
      <span v-else-if="other" class="bad">This name is used for something else.</span>
      <span v-else-if="same && kind === 'image'" class="warn">Replaces the image of that name.</span>
      <button class="main" :disabled="!ready" @click="save">Save {{ TITLES[kind].toLowerCase() }}</button>
    </template>
  </ModalBox>
</template>

<style scoped>
.stage {
  height: min(62dvh, 640px);
}
.seg {
  display: inline-flex;
}
.seg button {
  border-radius: 0;
}
.seg button:first-child {
  border-radius: 8px 0 0 8px;
}
.seg button:last-child {
  border-radius: 0 8px 8px 0;
}
.seg button + button {
  border-left: 0;
}
.seg [aria-checked="true"] {
  background: var(--accent);
  color: var(--on-accent);
}
.name {
  flex: 1 1 180px;
  max-width: 320px;
}
</style>
