<script setup lang="ts">
import { Maximize, ZoomIn, ZoomOut } from "lucide-vue-next";
// Shows a screenshot that can be zoomed, moved and marked with a box.
// Mouse: drag marks a box, wheel zooms, right or middle button moves the picture.
// Touch: one finger marks a box, two fingers zoom and move.
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from "vue";
import { type Corner, type Point, type Rect, type Size, type View, contains, cornerAt, dragCorner, fit, growRect, keepVisible, moveRect, pinch, rectBetween, toImage, toStage, zoomAt } from "../lib/geometry";

export interface Mark {
  rect: Rect;
  kind: "good" | "bad";
}
const props = defineProps<{ src: string; width: number; height: number; marks?: Mark[]; selectable?: boolean; point?: boolean }>();
const selection = defineModel<Rect | null>("selection", { default: null });

const root = useTemplateRef<HTMLElement>("root");
const stage = ref<Size>({ w: 1, h: 1 });
const view = ref<View>({ s: 1, tx: 0, ty: 0 });
const img = computed<Size>(() => ({ w: props.width, h: props.height }));
const MAX_ZOOM = 12;
const minZoom = () => Math.min(fit(img.value, stage.value).s, 1) * 0.5;
let touched = false;

function refit() {
  touched = false;
  view.value = fit(img.value, stage.value);
}
function setView(v: View) {
  touched = true;
  view.value = keepVisible(v, img.value, stage.value);
}
function zoom(factor: number, at: Point = { x: stage.value.w / 2, y: stage.value.h / 2 }) {
  setView(zoomAt(view.value, at, factor, minZoom(), MAX_ZOOM));
}
watch(() => [props.width, props.height], refit);

function measure() {
  stage.value = { w: Math.max(root.value!.clientWidth, 1), h: Math.max(root.value!.clientHeight, 1) };
  if (!touched) refit();
}
let observer: ResizeObserver | undefined;
onMounted(() => {
  measure(); // before the first paint, so the picture never jumps
  observer = new ResizeObserver(measure);
  observer.observe(root.value!);
});
onBeforeUnmount(() => observer?.disconnect());

type Drag =
  | { kind: "new"; from: Point; before: Rect | null }
  | { kind: "corner"; corner: Corner; start: Rect }
  | { kind: "move"; from: Point; start: Rect }
  | { kind: "pan"; from: Point; start: View }
  | { kind: "pinch"; from: [Point, Point]; start: View };
const pointers = new Map<number, Point>();
let drag: Drag | null = null;

function local(e: PointerEvent | WheelEvent): Point {
  const r = root.value!.getBoundingClientRect();
  return { x: e.clientX - r.left, y: e.clientY - r.top };
}
function down(e: PointerEvent) {
  root.value!.setPointerCapture(e.pointerId);
  const p = local(e);
  pointers.set(e.pointerId, p);
  if (pointers.size === 2) {
    // A second finger turns an unfinished box into a zoom.
    if (drag?.kind === "new") selection.value = drag.before;
    if (drag?.kind === "corner" || drag?.kind === "move") selection.value = drag.start;
    drag = { kind: "pinch", from: [...pointers.values()] as [Point, Point], start: view.value };
  } else if (pointers.size === 1) {
    const sel = selection.value;
    const reach = e.pointerType === "touch" ? 30 : 12;
    const corner = sel && cornerAt(view.value, sel, p, reach);
    if (!props.selectable || e.button > 0) drag = { kind: "pan", from: p, start: view.value };
    else if (props.point) {
      // One spot: it follows the finger until it lifts.
      drag = { kind: "new", from: p, before: sel };
      selection.value = spot(p);
    } else if (sel && corner) drag = { kind: "corner", corner, start: sel };
    else if (sel && contains(sel, toImage(view.value, p))) drag = { kind: "move", from: p, start: sel };
    else drag = { kind: "new", from: p, before: sel };
  }
}
function spot(p: Point): Rect {
  const i = toImage(view.value, p);
  const c = (v: number, max: number) => Math.min(Math.max(Math.floor(v), 0), max - 1);
  return { x: c(i.x, img.value.w), y: c(i.y, img.value.h), w: 1, h: 1 };
}
function move(e: PointerEvent) {
  if (!pointers.has(e.pointerId) || !drag) return;
  const p = local(e);
  pointers.set(e.pointerId, p);
  if (drag.kind === "pinch" && pointers.size === 2) {
    setView(pinch(drag.start, drag.from, [...pointers.values()] as [Point, Point], minZoom(), MAX_ZOOM));
  } else if (drag.kind === "pan") {
    setView({ s: drag.start.s, tx: drag.start.tx + p.x - drag.from.x, ty: drag.start.ty + p.y - drag.from.y });
  } else if (drag.kind === "corner") {
    selection.value = dragCorner(drag.start, drag.corner, toImage(view.value, p), img.value);
  } else if (drag.kind === "move") {
    selection.value = moveRect(drag.start, (p.x - drag.from.x) / view.value.s, (p.y - drag.from.y) / view.value.s, img.value);
  } else if (drag.kind === "new" && props.point) {
    selection.value = spot(p);
  } else if (drag.kind === "new" && Math.hypot(p.x - drag.from.x, p.y - drag.from.y) > 4) {
    selection.value = rectBetween(toImage(view.value, drag.from), toImage(view.value, p), img.value);
  }
}
function up(e: PointerEvent) {
  pointers.delete(e.pointerId);
  // After a pinch, the finger that stays down must not start drawing.
  if (pointers.size === 0) drag = null;
  else if (drag?.kind === "pinch") drag = { kind: "pan", from: [...pointers.values()][0], start: view.value };
}
function key(e: KeyboardEvent) {
  const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  if (step && selection.value) {
    e.preventDefault();
    selection.value = e.shiftKey ? growRect(selection.value, step[0], step[1], img.value) : moveRect(selection.value, step[0], step[1], img.value);
  }
}

const layer = computed(() => ({
  width: `${props.width}px`,
  height: `${props.height}px`,
  transform: `translate(${view.value.tx}px, ${view.value.ty}px) scale(${view.value.s})`,
  imageRendering: (view.value.s >= 3 ? "pixelated" : "auto") as "pixelated" | "auto",
}));
function place(r: Rect) {
  const b = toStage(view.value, r);
  return { left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` };
}
</script>

<template>
  <div
    ref="root"
    class="stage"
    :class="{ selectable }"
    tabindex="0"
    role="application"
    aria-label="Screenshot. Drag to mark a box. Arrow keys move the box, Shift and arrow keys resize it."
    @pointerdown="down"
    @pointermove="move"
    @pointerup="up"
    @pointercancel="up"
    @wheel.prevent="(e) => zoom(Math.exp(-e.deltaY * 0.0015), local(e))"
    @keydown="key"
    @contextmenu.prevent
  >
    <img :src="src" :style="layer" alt="" draggable="false" />
    <div v-for="(m, i) in marks" :key="i" class="mark" :class="m.kind" :style="place(m.rect)" />
    <div v-if="selection && point" class="spot" :style="{ left: `${toStage(view, selection).x + view.s / 2}px`, top: `${toStage(view, selection).y + view.s / 2}px` }" />
    <div v-else-if="selection" class="box" :style="place(selection)"><i /><i /><i /><i /></div>
    <div class="tools" @pointerdown.stop>
      <span v-if="selection" class="num">{{ point ? `${selection.x}, ${selection.y}` : `${selection.w} × ${selection.h}` }}</span>
      <button class="icon" title="Zoom out" aria-label="Zoom out" @click="zoom(0.7)"><ZoomOut /></button>
      <button class="icon" title="Zoom in" aria-label="Zoom in" @click="zoom(1.4)"><ZoomIn /></button>
      <button class="icon" title="Fit" aria-label="Fit" @click="refit"><Maximize /></button>
    </div>
  </div>
</template>

<style scoped>
.stage {
  position: relative;
  overflow: hidden;
  min-height: 220px;
  border-radius: var(--radius);
  background: var(--stage);
  touch-action: none;
  user-select: none;
}
.stage.selectable {
  cursor: crosshair;
}
img {
  position: absolute;
  left: 0;
  top: 0;
  max-width: none;
  transform-origin: 0 0;
}
.mark,
.box {
  position: absolute;
  pointer-events: none;
}
.mark {
  border: 3px solid;
  box-shadow: 0 0 0 1px #000a;
}
.mark.good {
  border-color: #58e08f;
}
.mark.bad {
  border-color: #ff9d5c;
}
.box {
  outline: 2px solid #60a5fa;
  box-shadow: 0 0 0 9999px #0007;
}
.spot {
  position: absolute;
  width: 34px;
  height: 34px;
  margin: -17px;
  border: 3px solid #60a5fa;
  border-radius: 50%;
  box-shadow: 0 0 0 1px #000a, inset 0 0 0 1px #000a;
  background: radial-gradient(#60a5fa 0 3px, transparent 4px);
  pointer-events: none;
}
.box i {
  position: absolute;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: #60a5fa;
  border: 2px solid #161618;
}
.box i:nth-child(1) {
  left: -8px;
  top: -8px;
}
.box i:nth-child(2) {
  right: -8px;
  top: -8px;
}
.box i:nth-child(3) {
  left: -8px;
  bottom: -8px;
}
.box i:nth-child(4) {
  right: -8px;
  bottom: -8px;
}
.tools {
  position: absolute;
  right: 8px;
  top: 8px;
  display: flex;
  gap: 6px;
  align-items: center;
  padding: 4px;
  border-radius: 10px;
  background: #141416cc;
  color: #e8e8ea;
}
.tools span {
  padding: 0 6px;
}
.tools button {
  min-height: 34px;
  padding: 2px 12px;
  border-color: #ffffff30;
  background: #ffffff14;
}
</style>
