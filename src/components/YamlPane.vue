<script setup lang="ts">
// The script as text, with its mistakes marked.
import { yaml } from "@codemirror/lang-yaml";
import { type Diagnostic, lintGutter, setDiagnostics } from "@codemirror/lint";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { basicSetup } from "codemirror";
import { onBeforeUnmount, onMounted, useTemplateRef, watch } from "vue";
import type { Problem } from "../lib/backend";

const props = defineProps<{ text: string; problems: Problem[]; line: number }>();
const emit = defineEmits<{ change: [text: string] }>();
const el = useTemplateRef<HTMLElement>("el");
let view: EditorView | undefined;
/** Text this editor already knows about. */
let known = "";

function mark() {
  if (!view) return;
  const doc = view.state.doc;
  const marks: Diagnostic[] = props.problems.map((p) => {
    const line = doc.line(Math.min(Math.max(p.line, 1), doc.lines));
    const start = line.from + (line.text.length - line.text.trimStart().length);
    return { from: Math.min(start, line.to), to: line.to, severity: p.warning ? "warning" : "error", message: p.message };
  });
  view.dispatch(setDiagnostics(view.state, marks));
}
function jump() {
  if (!view || props.line < 1) return;
  const line = view.state.doc.line(Math.min(props.line, view.state.doc.lines));
  view.dispatch({ selection: { anchor: line.from }, effects: EditorView.scrollIntoView(line.from, { y: "center" }) });
}

onMounted(() => {
  known = props.text;
  view = new EditorView({
    parent: el.value!,
    state: EditorState.create({
      doc: props.text,
      extensions: [
        basicSetup,
        yaml(),
        lintGutter(),
        EditorState.tabSize.of(2),
        // Tab writes spaces: YAML allows nothing else.
        keymap.of([{ key: "Tab", run: (v) => (v.dispatch(v.state.replaceSelection("  ")), true) }]),
        EditorView.updateListener.of((u) => {
          if (!u.docChanged) return;
          const now = u.state.doc.toString();
          if (now === known) return; // it came from outside
          known = now;
          emit("change", now);
        }),
        EditorView.contentAttributes.of({ autocapitalize: "off", autocorrect: "off", spellcheck: "false", "aria-label": "Script as YAML" }),
      ],
    }),
  });
  mark();
  jump();
});
onBeforeUnmount(() => view?.destroy());
watch(
  () => props.text,
  (t) => {
    if (!view || t === known) return;
    known = t;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: t } });
  },
);
watch(() => props.problems, mark);
watch(() => props.line, jump);
</script>

<template>
  <div ref="el" class="yaml" />
</template>

<style scoped>
.yaml {
  min-height: 300px;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: var(--radius);
  background: var(--panel);
}
.yaml :deep(.cm-editor) {
  max-height: calc(100dvh - 250px);
  min-height: 300px;
  outline: none;
}
.yaml :deep(.cm-scroller) {
  font: 13.5px/1.6 var(--mono);
}
.yaml :deep(.cm-gutters) {
  border-right-color: var(--line);
  background: var(--sunk);
  color: var(--soft);
}
.yaml :deep(.cm-activeLine),
.yaml :deep(.cm-activeLineGutter) {
  background: color-mix(in srgb, var(--accent) 9%, transparent);
}
.yaml :deep(.cm-cursor) {
  border-left-color: var(--ink);
}
.yaml :deep(.cm-selectionBackground) {
  background: color-mix(in srgb, var(--accent) 28%, transparent) !important;
}
.yaml :deep(.cm-tooltip) {
  border-color: var(--line);
  background: var(--panel);
  color: var(--ink);
}
@media (prefers-color-scheme: dark) {
  .yaml :deep(.ͼe) {
    color: #8fd0a5;
  }
  .yaml :deep(.ͼb) {
    color: #c4a7f0;
  }
  .yaml :deep(.ͼd),
  .yaml :deep(.ͼc) {
    color: #f0b98a;
  }
  .yaml :deep(.ͼl) {
    color: #7fc4d6;
  }
  .yaml :deep(.ͼm) {
    color: #7f9599;
  }
}
</style>
