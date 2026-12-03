<script setup lang="ts">
import { Camera } from "lucide-vue-next";
// Chooses an image, point or area, or makes a new one from the screen.
import { computed, ref } from "vue";
import type { PlaceInfo, Vocabulary } from "../lib/backend";
import CaptureDialog from "./CaptureDialog.vue";
import ModalBox from "./ModalBox.vue";
import ThumbImage from "./ThumbImage.vue";

const props = defineProps<{ game: string; words: Vocabulary; kinds: ("image" | "point" | "area")[]; many?: boolean; chosen?: string[] }>();
const emit = defineEmits<{ close: []; choose: [names: string[]]; made: [] }>();

const filter = ref("");
const picked = ref<string[]>([...(props.chosen ?? [])]);
const making = ref(false);
const asked = ref<PlaceInfo | null>(null);
const index = ref<string[]>([]);

const fits = (n: string) => !filter.value || n.includes(filter.value.toLowerCase());
const images = computed(() => (props.kinds.includes("image") ? props.words.images.filter(fits) : []));
const places = computed(() => [
  ...(props.kinds.includes("point") ? props.words.points.map((p) => ({ ...p, kind: "point" })) : []),
  ...(props.kinds.includes("area") ? props.words.areas.map((p) => ({ ...p, kind: "area" })) : []),
].filter((p) => fits(p.name)));

function choose(name: string) {
  if (!props.many) return emit("choose", [name]);
  picked.value = picked.value.includes(name) ? picked.value.filter((n) => n !== name) : [...picked.value, name];
}
function choosePlace(p: PlaceInfo) {
  if (!p.shape.length) return choose(p.name);
  asked.value = p;
  index.value = p.shape.map(() => "1");
}
function withIndex() {
  emit("choose", [asked.value!.name + index.value.map((i) => `[${i.trim() || 1}]`).join("")]);
}
function made(name: string) {
  making.value = false;
  emit("made");
  choose(name);
}
</script>

<template>
  <ModalBox :title="many ? 'Choose images' : 'Choose what'" wide @close="emit('close')">
    <div class="row tight">
      <input v-model="filter" class="grow" placeholder="Search" aria-label="Search" />
      <button class="main icon" @click="making = true" aria-label="New from the screen" title="New from the screen"><Camera /></button>
    </div>

    <template v-if="asked">
      <p><b>{{ asked.name }}</b> is a list. Which one? A formula works too, like <span class="mono">wave + 1</span>.</p>
      <div class="row">
        <label v-for="(n, i) in asked.shape" :key="i" class="field">
          <span>{{ asked.shape.length > 1 ? `Position ${i + 1}, 1 to ${n}` : `1 to ${n}` }}</span>
          <input v-model="index[i]" />
        </label>
      </div>
      <div class="row"><button class="main" @click="withIndex">Use</button><button @click="asked = null">Back</button></div>
    </template>

    <template v-else>
      <div v-if="images.length" class="grid">
        <button v-for="n in images" :key="n" :class="{ on: picked.includes(n) }" @click="choose(n)">
          <span class="pic"><ThumbImage :game="game" :name="n" /></span><span class="cut">{{ n }}</span>
        </button>
      </div>
      <div v-if="places.length" class="row">
        <button v-for="p in places" :key="p.name" :class="{ on: picked.includes(p.name) }" @click="choosePlace(p)">
          {{ p.name }}<span class="soft">{{ p.kind }}{{ p.shape.length ? ` list, ${p.shape.join(" × ")}` : "" }}</span>
        </button>
      </div>
      <p v-if="!images.length && !places.length" class="empty">Nothing here yet. Press New from the screen.</p>
    </template>

    <template v-if="many" #actions>
      <span class="soft grow">{{ picked.join(", ") }}</span>
      <button @click="emit('close')">Cancel</button>
      <button class="main" @click="emit('choose', picked)">Done</button>
    </template>
    <CaptureDialog v-if="making" :game="game" :kinds="kinds" @close="making = false" @saved="made" />
  </ModalBox>
</template>

<style scoped>
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
  gap: 8px;
}
.grid button {
  flex-direction: column;
  min-height: 92px;
  padding: 8px;
}
.pic {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 52px;
  overflow: hidden;
}
.pic :deep(img) {
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.on {
  border-color: var(--accent);
  box-shadow: inset 0 0 0 1px var(--accent);
}
</style>
