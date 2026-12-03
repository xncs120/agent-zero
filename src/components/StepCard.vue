<script setup lang="ts">
import { ArrowDown, ArrowUp, ChevronDown, ChevronUp, Copy, Ellipsis, FlaskConical, Trash2 } from "lucide-vue-next";
// One step with its settings and the steps inside it.
import { computed, nextTick, ref, useTemplateRef, watch } from "vue";
import { colour, useEditor } from "../lib/editor";
import { type ListRef, type StepView, summary } from "../lib/scriptDoc";
import FieldInput from "./FieldInput.vue";
import StepList from "./StepList.vue";

const props = defineProps<{ step: StepView; list: ListRef; index: number }>();
const ed = useEditor();
const root = useTemplateRef<HTMLElement>("root");

const spec = computed(() => props.step.spec);
const title = computed(() => spec.value?.title ?? (props.step.name || "Unknown step"));
const tint = computed(() => colour(spec.value?.group ?? ""));
const open = ref(false);
const menu = ref(false);

/** Settings that are in use, or all of them once opened. */
const extras = computed(() => (spec.value?.extra ?? []).filter((e) => open.value || e.key in props.step.extras || always(e.key)));
const always = (key: string) => ["from", "best", "with"].includes(key) || (key === "to" && spec.value?.name === "swipe" && "to" in props.step.extras);
const hidden = computed(() => (spec.value?.extra ?? []).some((e) => !(e.key in props.step.extras) && !always(e.key)));
/** Problems of this step itself, not of the steps inside it. */
const problems = computed(() => {
  const inner = innerLines.value;
  const [from, to] = range.value;
  return ed.problems.value.filter((p) => p.line >= from && p.line < to && !inner.some(([a, b]) => p.line >= a && p.line < b));
});
const range = computed<[number, number]>(() => {
  const next = ed.view.value.steps(props.list)[props.index + 1];
  return [props.step.line, next ? next.line : endLine()];
});
function endLine(): number {
  const text = ed.view.value.open;
  const node = text.doc.getIn(props.step.path, true) as { range?: [number, number, number] } | undefined;
  return node?.range ? text.lines.linePos(Math.max(node.range[1] - 1, node.range[0])).line + 1 : props.step.line + 1;
}
/** Lines that belong to the steps inside this one. */
const innerLines = computed<[number, number][]>(() => {
  if (spec.value?.body !== "steps") return [];
  const lines = ed.view.value.steps(ed.view.value.body(props.step)).map((s) => s.line);
  return lines.length ? [[Math.min(...lines), range.value[1]]] : [];
});
function act(f: () => void) {
  menu.value = false;
  f();
}
function setMain(v: unknown) {
  ed.change((d) => d.setMain(props.step, v));
}

// Jump here when the log or a problem points at this step.
watch(
  ed.wanted,
  async (line) => {
    if (line === props.step.line) {
      await nextTick();
      root.value?.scrollIntoView({ block: "center", behavior: "smooth" });
    }
  },
  { immediate: true },
);
const jumped = computed(() => ed.wanted.value === props.step.line);
</script>

<template>
  <article ref="root" class="step" :class="{ jumped, bad: problems.some((p) => !p.warning) }" :style="{ '--tint': tint }">
    <p v-if="step.comment" class="soft comment">{{ step.comment }}</p>
    <div class="head">
      <span class="grip" title="Drag to move" aria-hidden="true">⠿</span>
      <b class="title" :class="{ bad: !spec }">{{ title }}</b>
      <span v-if="!spec" class="soft cut grow">{{ summary(step) }}</span>
      <div class="tools">
        <button v-if="hidden || open" class="plain icon" :aria-expanded="open" :title="open ? 'Fewer settings' : 'More settings'" :aria-label="open ? 'Fewer settings' : 'More settings'" @click="open = !open"><ChevronUp v-if="open" /><ChevronDown v-else /></button>
        <button class="plain icon" :aria-expanded="menu" aria-label="Step menu" @click="menu = !menu"><Ellipsis /></button>
      </div>
    </div>

    <!-- What the buttons open comes right under the title. -->
    <div v-if="menu" class="row menu">
      <button v-if="ed.try" title="Try this step" aria-label="Try this step" @click="act(() => ed.try!(step))"><FlaskConical /></button>
      <button title="Duplicate" aria-label="Duplicate" @click="act(() => ed.change((d) => d.duplicate(list, index)))"><Copy /></button>
      <button title="Move up" aria-label="Move up" :disabled="index === 0 || list.kind === 'inline'" @click="act(() => ed.change((d) => d.move(list, index, list, index - 1)))"><ArrowUp /></button>
      <button title="Move down" aria-label="Move down" :disabled="list.kind === 'inline'" @click="act(() => ed.change((d) => d.move(list, index, list, index + 1)))"><ArrowDown /></button>
      <button class="danger" title="Delete" aria-label="Delete" @click="act(() => ed.change((d) => d.remove(list, index)))"><Trash2 /></button>
    </div>
    <p v-if="open && spec" class="soft">{{ spec.help }}</p>
    <div v-if="extras.length" class="extras">
      <template v-for="e in extras" :key="e.key">
        <FieldInput v-if="e.kind === 'yesNo'" :kind="e.kind" :value="step.extras[e.key]" :label="e.title" @change="(v) => ed.change((d) => d.setExtra(step, e.key, v))" />
        <label v-else class="field">
          <span>{{ e.title }}</span>
          <FieldInput :kind="e.kind" :value="step.extras[e.key]" :label="e.title" :hint="e.default" :options="e.options" :lists="e.key === 'from'" @change="(v) => ed.change((d) => d.setExtra(step, e.key, v))" />
        </label>
      </template>
    </div>

    <!-- The step's own setting, then what is wrong with the step. -->
    <FieldInput v-if="spec && spec.main.kind !== 'none'" :kind="spec.main.kind" :value="step.main" :label="spec.main.title || title" :hint="spec.main.default" @change="setMain" />
    <p v-for="(p, i) in problems" :key="i" :class="p.warning ? 'warn' : 'bad'">{{ p.message }}</p>

    <!-- steps inside -->
    <StepList v-if="spec?.body === 'steps'" :list="ed.view.value.body(step)" />
  </article>
</template>

<style scoped>
/* Everything inside a step starts at the same left edge. */
.step {
  display: grid;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-left: 4px solid var(--tint);
  border-radius: 8px;
  background: var(--panel);
}
.step.bad {
  border-color: var(--bad);
  border-left-color: var(--bad);
}
.step.jumped {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.comment {
  white-space: pre-line;
}
/* The title on the left, its buttons on the right. */
.head {
  display: flex;
  gap: 6px;
  align-items: center;
  min-width: 0;
}
.grip {
  flex: none;
  color: var(--soft);
  cursor: grab;
  touch-action: none;
}
.title {
  font-weight: 600;
}
.title.bad {
  color: var(--bad);
}
.tools {
  display: flex;
  flex: none;
  align-items: center;
  margin-left: auto;
}
.menu button {
  min-height: 34px;
  padding: 2px 12px;
}
.extras {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(190px, 100%), 1fr));
  gap: 8px 12px;
  align-items: end;
}
</style>
