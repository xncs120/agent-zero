<script setup lang="ts">
import { Crosshair } from "lucide-vue-next";
// Changes an image, point or area: its name, everywhere it is used, and where it is.
import { computed, ref } from "vue";
import { errorText, useBackend } from "../lib/app";
import type { Renamed } from "../lib/backend";
import { type Place, asName, nameProblem, setImageArea, setPlace } from "../lib/gameDoc";
import ModalBox from "./ModalBox.vue";

export type PlaceKind = "image" | "point" | "area";
const props = defineProps<{
  game: string;
  kind: PlaceKind;
  name: string;
  /** Every name in use, so a second one can be refused. */
  taken: string[];
  /** A single point or area. Null for lists. */
  place?: Place | null;
  /** How many places a list has. */
  count?: number;
  /** Images: where it is looked for now. */
  look?: Place | string;
  /** Images: the areas it can be looked for in. */
  areas?: string[];
}>();
const emit = defineEmits<{ close: []; saved: [name: string, renamed: Renamed | null]; capture: [] }>();
const b = useBackend();

const name = ref(props.name);
const problem = ref("");
const busy = ref(false);
const TITLES: Record<PlaceKind, string> = { image: "image", point: "point", area: "area" };

const badName = computed(() => (name.value === "" ? "A name is needed." : nameProblem(name.value) || (name.value !== props.name && props.taken.includes(name.value) ? "This name is used for something else." : "")));

// ---- images: where to look
const lookNow = typeof props.look === "string" ? `area:${props.look}` : props.look ? "near" : "";
const look = ref(lookNow);
const lookAreas = computed(() => {
  const all = [...(props.areas ?? [])];
  if (typeof props.look === "string" && !all.includes(props.look)) all.unshift(props.look);
  return all;
});

// ---- points and areas: from which edges, and how far
const ACROSS = [
  ["left", "From the left"],
  ["center", "From the centre"],
  ["right", "From the right"],
] as const;
const DOWN = [
  ["top", "From the top"],
  ["middle", "From the middle"],
  ["bottom", "From the bottom"],
] as const;
const p = props.place ?? {};
const across = ref<string>(ACROSS.find(([k]) => k in p)?.[0] ?? "left");
const down = ref<string>(DOWN.find(([k]) => k in p)?.[0] ?? "top");
const x = ref(String(p[across.value] ?? 0));
const y = ref(String(p[down.value] ?? 0));
const width = ref(String(p.width ?? 100));
const height = ref(String(p.height ?? 100));
const number = (t: string) => (t.trim() === "" ? NaN : Number(t));
const newPlace = computed<Place>(() => ({
  [across.value]: number(x.value),
  [down.value]: number(y.value),
  ...(props.kind === "area" ? { width: number(width.value), height: number(height.value) } : {}),
}));
const placeBefore = JSON.stringify(newPlace.value);
const badPlace = computed(() => {
  if (!props.place) return "";
  const v = newPlace.value;
  if (Object.values(v).some((n) => !Number.isFinite(n))) return "Use numbers.";
  if (props.kind === "area" && (v.width < 1 || v.height < 1)) return "Width and height must be at least 1.";
  return "";
});

const changed = computed(() => name.value !== props.name || look.value !== lookNow || (!!props.place && JSON.stringify(newPlace.value) !== placeBefore));
const ready = computed(() => changed.value && !badName.value && !badPlace.value && !busy.value);

async function save() {
  if (!ready.value) return;
  busy.value = true;
  problem.value = "";
  try {
    // Places first, under the old name; the new name then goes everywhere at once.
    const f = await b.readFile(props.game, "game.yaml");
    let text = f.text;
    if (props.kind === "image" && look.value !== lookNow) {
      text = setImageArea(text, props.name, look.value === "" ? null : look.value === "near" ? (props.look as Place) : look.value.slice(5));
    }
    if (props.kind !== "image" && props.place && JSON.stringify(newPlace.value) !== placeBefore) {
      text = setPlace(text, props.kind === "point" ? "points" : "areas", props.name, newPlace.value, false);
    }
    if (text !== f.text) await b.writeFile(props.game, "game.yaml", text, f.version);
    const renamed = name.value !== props.name ? await b.renamePlace(props.game, props.name, name.value) : null;
    emit("saved", name.value, renamed);
  } catch (e) {
    problem.value = errorText(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <ModalBox :title="`Edit ${TITLES[kind]}`" @close="emit('close')">
    <form class="stack" @submit.prevent="save">
      <label class="field">
        <span>Name</span>
        <input v-model.trim="name" class="mono" maxlength="40" spellcheck="false" autocapitalize="off" autofocus @change="name = asName(name)" />
      </label>
      <p v-if="badName" class="bad">{{ badName }}</p>
      <p v-else-if="name !== props.name" class="soft">Scripts and rules that use {{ props.name }} will use {{ name }} instead.</p>

      <label v-if="kind === 'image'" class="field">
        <span>Look for it</span>
        <select v-model="look">
          <option value="">Anywhere on the screen</option>
          <option v-if="lookNow === 'near'" value="near">Near where it was cut</option>
          <option v-for="a in lookAreas" :key="a" :value="`area:${a}`">In the area {{ a }}</option>
        </select>
      </label>

      <template v-else-if="place">
        <div class="place">
          <span>Across</span>
          <select v-model="across" aria-label="Across, measured from">
            <option v-for="[k, t] in ACROSS" :key="k" :value="k">{{ t }}</option>
          </select>
          <input v-model="x" class="num" inputmode="decimal" aria-label="Across, distance" />
          <span>Down</span>
          <select v-model="down" aria-label="Down, measured from">
            <option v-for="[k, t] in DOWN" :key="k" :value="k">{{ t }}</option>
          </select>
          <input v-model="y" class="num" inputmode="decimal" aria-label="Down, distance" />
          <template v-if="kind === 'area'">
            <span>Width, height</span>
            <input v-model="width" class="num" inputmode="decimal" aria-label="Width" />
            <input v-model="height" class="num" inputmode="decimal" aria-label="Height" />
          </template>
        </div>
        <p v-if="badPlace" class="bad">{{ badPlace }}</p>
        <p v-else class="soft">In work units: the shorter side of the screen is 720.</p>
      </template>
      <p v-else class="soft">
        A list of {{ count }} {{ kind }}s. Change single ones in the <RouterLink :to="`/game/${game}/edit/game.yaml`">game file</RouterLink>.
      </p>

      <div v-if="kind !== 'image'" class="row">
        <button type="button" @click="emit('capture')"><Crosshair />Pick on the screen</button>
      </div>
      <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
    </form>
    <template #actions>
      <button @click="emit('close')">Cancel</button>
      <button class="main" :disabled="!ready" @click="save">{{ busy ? "Saving…" : "Save" }}</button>
    </template>
  </ModalBox>
</template>

<style scoped>
.place {
  display: grid;
  grid-template-columns: auto minmax(0, 1.4fr) minmax(0, 1fr);
  gap: 6px 8px;
  align-items: center;
}
.place > span {
  font-size: 0.88em;
  color: var(--soft);
}
</style>
