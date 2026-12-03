<script setup lang="ts">
import { Plus } from "lucide-vue-next";
// A list of steps that can be sorted by dragging, also into other lists.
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
onMounted(() => {
  sortable = Sortable.create(el.value!, {
    group: "steps",
    handle: ".grip",
    draggable: ".entry",
    animation: 120,
    // The browser's own dragging does not work in every app window.
    forceFallback: true,
    fallbackOnBody: true,
    fallbackTolerance: 4,
    delayOnTouchOnly: true,
    delay: 120,
    onEnd({ item, from, to, oldDraggableIndex, newDraggableIndex }) {
      if (oldDraggableIndex === undefined || newDraggableIndex === undefined) return;
      if (from === to && oldDraggableIndex === newDraggableIndex) return;
      // Put the element back: the page is drawn from the script, which changes now.
      item.remove();
      from.insertBefore(item, from.querySelectorAll(":scope > .entry")[oldDraggableIndex] ?? null);
      const a = JSON.parse(from.dataset.list!) as ListRef;
      const b = JSON.parse(to.dataset.list!) as ListRef;
      ed.change((v) => v.move(a, oldDraggableIndex, b, newDraggableIndex));
    },
  });
});
onBeforeUnmount(() => sortable?.destroy());
</script>

<template>
  <div class="list" :class="{ top }">
    <div ref="el" class="items" :data-list="JSON.stringify(list)">
      <div v-for="(s, i) in steps" :key="`${i}-${s.name}`" class="entry"><StepCard :step="s" :list="list" :index="i" /></div>
    </div>
    <div><button class="add" @click="ed.add(list, steps.length)"><Plus />Add step</button></div>
  </div>
</template>

<style scoped>
.list {
  display: grid;
  gap: 8px;
  padding-left: 14px;
}
.list.top {
  padding-left: 0;
}
.items {
  display: grid;
  gap: 8px;
  min-height: 8px;
}
.add {
  min-height: 34px;
  padding: 2px 12px;
  border-style: dashed;
  color: var(--soft);
  font-size: 0.92em;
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
