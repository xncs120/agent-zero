<script setup lang="ts">
import { Plus } from "lucide-vue-next";
// A list of steps that can be sorted by dragging, also into the lists inside steps and out of them.
import Sortable from "sortablejs";
import { computed, onBeforeUnmount, onMounted, useTemplateRef } from "vue";
import { useEditor } from "../lib/editor";
import type { ListRef } from "../lib/scriptDoc";
import StepCard from "./StepCard.vue";

const props = defineProps<{ list: ListRef; top?: boolean }>();
const ed = useEditor();
const el = useTemplateRef<HTMLElement>("el");
const steps = computed(() => ed.view.value.steps(props.list));

let sortable: Sortable | undefined;
/** What came after the dragged step, to put it back before the script changes. */
let home: Node | null = null;
onMounted(() => {
  sortable = Sortable.create(el.value!, {
    group: "steps",
    draggable: ".entry",
    // A step is picked up anywhere except on what is typed into or pressed, and not from a window it opened.
    filter: "input, select, textarea, button, a, dialog",
    preventOnFilter: false,
    animation: 120,
    // The browser's own dragging does not work in every app window.
    forceFallback: true,
    fallbackOnBody: true,
    fallbackTolerance: 4,
    // On a touch screen a step is picked up by holding it, so that swiping still scrolls.
    delayOnTouchOnly: true,
    delay: 300,
    touchStartThreshold: 5,
    onStart({ item }) {
      home = item.nextSibling;
      document.body.classList.add("dragging-steps");
    },
    onEnd({ item, from, to, oldDraggableIndex, newDraggableIndex }) {
      document.body.classList.remove("dragging-steps");
      // Put the element back where it was: the page is drawn from the script, which changes now.
      if (item.parentNode !== from || item.nextSibling !== home) from.insertBefore(item, home?.parentNode === from ? home : null);
      if (oldDraggableIndex === undefined || newDraggableIndex === undefined) return;
      if (from === to && oldDraggableIndex === newDraggableIndex) return;
      const a = JSON.parse(from.dataset.list!) as ListRef;
      const b = JSON.parse(to.dataset.list!) as ListRef;
      ed.change((v) => v.move(a, oldDraggableIndex, b, newDraggableIndex));
    },
  });
});
onBeforeUnmount(() => {
  sortable?.destroy();
  document.body.classList.remove("dragging-steps");
});
</script>

<template>
  <div class="list" :class="{ top }">
    <!-- Add step belongs to the list, so a step dropped on it goes to the end of this list, also when it is empty. -->
    <div ref="el" class="items" :data-list="JSON.stringify(list)">
      <div v-for="(s, i) in steps" :key="`${i}-${s.name}`" class="entry"><StepCard :step="s" :list="list" :index="i" /></div>
      <div class="end"><button class="add" @click="ed.add(list, steps.length)"><Plus />Add step</button></div>
    </div>
  </div>
</template>

<style scoped>
.list {
  padding-left: 14px;
}
.list.top {
  padding-left: 0;
}
.items {
  display: grid;
  gap: 8px;
}
/* Last even while a step dragged here is placed after it. */
.end {
  order: 1;
}
.add {
  min-height: 34px;
  padding: 2px 12px;
  border-style: dashed;
  color: var(--soft);
  font-size: 0.92em;
}
/* While a step is dragged, every Add step shows that a step can be dropped there. */
:global(.dragging-steps) .add {
  border-color: var(--accent);
  color: var(--accent);
}
.sortable-ghost {
  opacity: 0.4;
}
@media (max-width: 560px) {
  .list {
    padding-left: 4px;
  }
}
</style>
