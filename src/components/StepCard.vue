<script setup lang="ts">
import { ArrowDown, ArrowUp, ChevronDown, ChevronUp, Copy, FlaskConical, Trash2 } from "lucide-vue-next";
// One step with its settings, the steps inside it and its buttons. Dragging it anywhere but on a field or button moves it.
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

/** Settings a step can't do without, shown even when empty, after the step's own value: where a swipe ends, the answers for another script. */
const always = (key: string) => key === "with" || (key === "to" && spec.value?.name === "swipe");
const companions = computed(() => (spec.value?.extra ?? []).filter((e) => always(e.key)));
/** The other settings, behind the ⌄ button. */
const optional = computed(() => (spec.value?.extra ?? []).filter((e) => !always(e.key)));
const used = computed(() => optional.value.some((e) => e.key in props.step.extras));
/** Open while one of its settings is in use, until closed. */
const open = ref(used.value);
watch(used, (u) => u && (open.value = true));

const last = computed(() => props.index === ed.view.value.steps(props.list).length - 1);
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
      <button
        v-if="optional.length"
        class="plain icon more"
        :aria-expanded="open"
        :title="open ? 'Fewer settings' : 'More settings'"
        :aria-label="open ? 'Fewer settings' : 'More settings'"
        @click="open = !open"
      >
        <ChevronUp v-if="open" /><ChevronDown v-else />
      </button>
    </div>

    <div v-if="open && optional.length" class="extras">
      <template v-for="e in optional" :key="e.key">
        <FieldInput v-if="e.kind === 'yesNo'" :kind="e.kind" :value="step.extras[e.key]" :label="e.title" @change="(v) => ed.change((d) => d.setExtra(step, e.key, v))" />
        <label v-else class="field">
          <span>{{ e.title }}</span>
          <FieldInput :kind="e.kind" :value="step.extras[e.key]" :label="e.title" :hint="e.default" :options="e.options" @change="(v) => ed.change((d) => d.setExtra(step, e.key, v))" />
        </label>
      </template>
    </div>

    <!-- The step's own setting and what goes with it, then what is wrong with the step. -->
    <template v-if="spec">
      <div v-if="companions.length" class="extras">
        <label class="field">
          <span>{{ spec.main.title }}</span>
          <FieldInput :kind="spec.main.kind" :value="step.main" :label="spec.main.title" :hint="spec.main.default" @change="setMain" />
        </label>
        <label v-for="e in companions" :key="e.key" class="field">
          <span>{{ e.title }}</span>
          <FieldInput :kind="e.kind" :value="step.extras[e.key]" :label="e.title" :hint="e.default" :options="e.options" @change="(v) => ed.change((d) => d.setExtra(step, e.key, v))" />
        </label>
      </div>
      <FieldInput v-else :kind="spec.main.kind" :value="step.main" :label="spec.main.title || title" :hint="spec.main.default" @change="setMain" />
    </template>
    <p v-for="(p, i) in problems" :key="i" :class="p.warning ? 'warn' : 'bad'">{{ p.message }}</p>

    <!-- steps inside -->
    <StepList v-if="spec?.body === 'steps'" :list="ed.view.value.body(step)" />

    <!-- The step's buttons come last: under its setting, or under the steps inside it. -->
    <div class="row actions">
      <button v-if="ed.try" class="icon" title="Try this step" aria-label="Try this step" @click="ed.try!(step)"><FlaskConical /></button>
      <button class="icon" title="Duplicate" aria-label="Duplicate" @click="ed.change((d) => d.duplicate(list, index))"><Copy /></button>
      <button class="icon" title="Move up" aria-label="Move up" :disabled="index === 0 || list.kind === 'inline'" @click="ed.change((d) => d.move(list, index, list, index - 1))"><ArrowUp /></button>
      <button class="icon" title="Move down" aria-label="Move down" :disabled="last || list.kind === 'inline'" @click="ed.change((d) => d.move(list, index, list, index + 1))"><ArrowDown /></button>
      <button class="icon danger" title="Delete" aria-label="Delete" @click="ed.change((d) => d.remove(list, index))"><Trash2 /></button>
    </div>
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
  /* Holding a step picks it up instead of selecting its words. */
  -webkit-user-select: none;
  user-select: none;
  -webkit-touch-callout: none;
}
.step :is(input, textarea) {
  -webkit-user-select: text;
  user-select: text;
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
/* The title on the left, the settings button on the right. */
.head {
  display: flex;
  gap: 6px;
  align-items: center;
  min-width: 0;
  min-height: 30px;
  cursor: grab;
}
.grip {
  flex: none;
  color: var(--soft);
  touch-action: none;
}
.title {
  font-weight: 600;
}
.title.bad {
  color: var(--bad);
}
.more {
  flex: none;
  margin-left: auto;
}
.extras {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(190px, 100%), 1fr));
  gap: 8px 12px;
  align-items: end;
}
</style>
