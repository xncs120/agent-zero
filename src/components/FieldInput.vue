<script setup lang="ts">
import { Crosshair, Image, ImagePlus, Plus, X } from "lucide-vue-next";
// One form field of a step, chosen by the kind of value.
import { computed, ref } from "vue";
import type { Field } from "../lib/backend";
import { useEditor } from "../lib/editor";
import { asList, asValue, listText } from "../lib/scriptDoc";
import TargetPicker from "./TargetPicker.vue";
import ThumbImage from "./ThumbImage.vue";

const props = defineProps<{ kind: Field; value: unknown; label: string; hint?: string; options?: string[] }>();
const emit = defineEmits<{ change: [value: unknown] }>();
const ed = useEditor();

const picking = ref(false);
const bad = ref("");
const text = computed(() => (Array.isArray(props.value) ? listText(props.value) : props.value === null || props.value === undefined ? "" : String(props.value)));
const names = computed(() => (Array.isArray(props.value) ? props.value.flat().map(String) : text.value ? [text.value] : []));
const areas = computed(() => ed.words.value.areas.filter((a) => !a.shape.length).map((a) => a.name));
const entries = computed(() => (props.value && typeof props.value === "object" && !Array.isArray(props.value) ? Object.entries(props.value as Record<string, unknown>) : []));
const plain = computed(() => typeof props.value !== "object" || props.value === null);
/** Every key the engine knows, in groups. A phone only has the Phone ones. */
const KEYS: [string, string[]][] = [
  ["Phone", ["back", "home", "recents", "notifications"]],
  ["Common", ["esc", "enter", "space", "tab", "backspace", "delete"]],
  ["Arrows", ["up", "down", "left", "right"]],
  ["Letters", [..."abcdefghijklmnopqrstuvwxyz"]],
  ["Digits", [..."0123456789"]],
  ["Function keys", Array.from({ length: 12 }, (_, i) => `F${i + 1}`)],
  ["More", ["insert", "pageup", "pagedown", "end", "shift", "ctrl", "alt"]],
];
/** A key that is not in the list, such as F20 or a formula, still shows. */
const ownKey = computed(() => (text.value && !KEYS.some(([, k]) => k.includes(text.value)) ? text.value : ""));

/** Digits are saved as numbers, as the YAML would have them. */
const keyValue = (k: string) => (/^\d$/.test(k) ? Number(k) : k);

function typed(e: Event) {
  const t = (e.target as HTMLInputElement).value;
  bad.value = "";
  if (props.kind === "names") {
    const l = asList(t);
    if (l === null) bad.value = "This list can't be read.";
    else emit("change", l);
  } else if (props.kind === "formula" || props.kind === "text") emit("change", t);
  else emit("change", asValue(t));
}
function picked(list: string[]) {
  picking.value = false;
  if (props.kind === "images") emit("change", list.length === 1 ? list[0] : list);
  else if (props.kind === "names") emit("change", [...(Array.isArray(props.value) ? props.value : []), ...list.filter((n) => !names.value.includes(n))]);
  else if (props.kind === "formula") {
    // Adds see(image) to the condition, so images can be picked instead of typed.
    const add = list.map((n) => `see(${n})`).join(" or ");
    const t = text.value.trim();
    if (add) emit("change", t ? `${t} and ${add}` : add);
  } else emit("change", list[0]);
}
function setEntry(key: string, value: unknown) {
  emit("change", { ...(props.value as object), [key]: value });
}
function dropEntry(key: string) {
  emit("change", Object.fromEntries(entries.value.filter(([k]) => k !== key)));
}
const free = computed(() => Object.keys((ed.view.value.top("ask") as object) ?? {}).filter((n) => !entries.value.some(([k]) => k === n)));
</script>

<template>
  <div class="input">
    <!-- an image or point -->
    <div v-if="kind === 'target'" class="row tight">
      <span v-if="ed.words.value.images.includes(text)" class="thumb"><ThumbImage :game="ed.game" :name="text" /></span>
      <input class="grow mono" :value="plain ? text : JSON.stringify(value)" :readonly="!plain" :aria-label="label" spellcheck="false" autocapitalize="off" @change="typed" />
      <button type="button" @click="picking = true" aria-label="Choose" title="Choose" class="icon"><Crosshair /></button>
    </div>

    <!-- several images -->
    <div v-else-if="kind === 'images'" class="row">
      <span v-for="n in names" :key="n" class="chip">
        <span v-if="ed.words.value.images.includes(n)" class="thumb"><ThumbImage :game="ed.game" :name="n" /></span>{{ n }}
      </span>
      <button type="button" :aria-label="`${label}: choose`" @click="picking = true"><Image /></button>
    </div>

    <div v-else-if="kind === 'names'" class="row tight">
      <input class="grow mono" :value="text" :placeholder="hint" :aria-label="label" spellcheck="false" autocapitalize="off" @change="typed" />
      <button type="button" @click="picking = true"><Plus />Add</button>
    </div>

    <select v-else-if="kind === 'area'" :value="text" :aria-label="label" @change="emit('change', ($event.target as HTMLSelectElement).value || null)">
      <option value="">—</option>
      <option v-if="text && !areas.includes(text)" :value="text">{{ text }}</option>
      <option v-for="a in areas" :key="a" :value="a">{{ a }}</option>
    </select>

    <select v-else-if="kind === 'script'" :value="text.replace(/\.yaml$/, '')" :aria-label="label" @change="emit('change', ($event.target as HTMLSelectElement).value)">
      <option value="">Choose a script</option>
      <option v-for="s in ed.words.value.scripts" :key="s" :value="s">{{ s }}</option>
    </select>

    <select v-else-if="kind === 'key'" :value="text" :aria-label="label" @change="emit('change', keyValue(($event.target as HTMLSelectElement).value))">
      <option v-if="!text" value="" disabled>Choose a key</option>
      <option v-if="ownKey" :value="ownKey">{{ ownKey }}</option>
      <optgroup v-for="[group, keys] in KEYS" :key="group" :label="group">
        <option v-for="k in keys" :key="k" :value="k">{{ k }}</option>
      </optgroup>
    </select>

    <select v-else-if="kind === 'choice'" :value="text || hint" :aria-label="label" @change="emit('change', ($event.target as HTMLSelectElement).value)">
      <option v-for="o in options" :key="o" :value="o">{{ o }}</option>
    </select>

    <label v-else-if="kind === 'yesNo'" class="check">
      <input type="checkbox" :checked="value === true || value === 'yes'" @change="emit('change', ($event.target as HTMLInputElement).checked || undefined)" /> {{ label }}
    </label>


    <div v-else-if="kind === 'vars'" class="vars">
      <div v-for="[k, v] in entries" :key="k" class="row tight">
        <span class="mono name cut">{{ k }}</span>
        <input class="grow mono" :value="Array.isArray(v) ? listText(v) : v === null ? '' : String(v)" :aria-label="`${label}: ${k}`" spellcheck="false" autocapitalize="off" @change="setEntry(k, asValue(($event.target as HTMLInputElement).value))" />
        <button type="button" class="plain icon" :aria-label="`Remove ${k}`" @click="dropEntry(k)"><X /></button>
      </div>
      <select v-if="free.length || !entries.length" aria-label="Add a variable" @change="(e) => { const t = e.target as HTMLSelectElement; if (t.value) setEntry(t.value, 0); t.value = ''; }">
        <option value="">{{ free.length ? "Add a variable" : "Add variables under Settings first" }}</option>
        <option v-for="n in free" :key="n" :value="n">{{ n }}</option>
      </select>
    </div>

    <div v-else-if="kind === 'formula'" class="row tight">
      <input class="grow mono" :value="text" :placeholder="hint" :aria-label="label" spellcheck="false" autocapitalize="off" @change="typed" />
      <button type="button" :aria-label="`${label}: add image`" @click="picking = true" title="Image" class="icon"><ImagePlus /></button>
    </div>

    <template v-else>
      <input
        :class="{ mono: kind !== 'text' }"
        :value="text"
        :placeholder="hint"
        :aria-label="label"
        spellcheck="false"
        :autocapitalize="kind === 'text' ? 'sentences' : 'off'"
        @change="typed"
      />
    </template>

    <p v-if="bad" class="bad">{{ bad }}</p>
    <TargetPicker
      v-if="picking"
      :game="ed.game"
      :words="ed.words.value"
      :kinds="kind === 'target' ? ['image', 'point'] : ['image']"
      :many="kind !== 'target' && kind !== 'formula'"
      :chosen="kind === 'images' ? names : []"
      @close="picking = false"
      @made="ed.reload()"
      @choose="picked"
    />
  </div>
</template>

<style scoped>
.input {
  display: grid;
  gap: 4px;
  min-width: 0;
}
/* A fixed box: any picture, tall or wide, is shrunk to fit and never spills out. */
.thumb {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 46px;
  height: 28px;
  overflow: hidden;
}
.thumb :deep(img) {
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.chip {
  display: inline-flex;
  gap: 6px;
  align-items: center;
  padding: 3px 10px 3px 5px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--sunk);
}
.vars {
  display: grid;
  gap: 6px;
}
.name {
  flex: 0 1 130px;
}
</style>
