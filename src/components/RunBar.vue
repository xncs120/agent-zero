<script setup lang="ts">
import { ScrollText, ShieldCheck, Square, X } from "lucide-vue-next";
// The running script, at the bottom of every page.
import { computed, nextTick, onMounted, ref, useTemplateRef, watch } from "vue";
import { RouterLink } from "vue-router";
import { onPc, useBackend } from "../lib/app";
import { useRun } from "../lib/run";

const run = useRun();
const open = ref(false);
const stopKey = ref("");
const stopKeyProblem = ref<string | null>(null);
const list = useTemplateRef<HTMLElement>("list");

onMounted(async () => {
  if (!onPc()) return;
  const s = await useBackend().pcStatus();
  stopKey.value = s.stopKey;
  stopKeyProblem.value = s.stopKeyProblem;
});

const shown = computed(() => run.current.value || run.last.value || run.problem.value);
const ended = computed(() => {
  const e = run.end.value;
  if (!e) return null;
  return e.kind === "failed" ? { bad: true, text: e.text } : { bad: false, text: e.kind === "stopped" ? "Stopped." : e.kind === "finished" ? e.text : "" };
});
const time = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
/** The steps so far and how the run ended. */
const lines = computed(() => run.lines.value.slice(-200));
const place = (file?: string, line?: number) => (file && run.last.value && file.endsWith(".yaml") ? `/game/${run.last.value.game}/edit/${file}?line=${line}` : "");

watch([lines, open], async () => {
  await nextTick();
  if (list.value) list.value.scrollTop = list.value.scrollHeight;
});
</script>

<template>
  <section v-if="shown" class="bar" aria-label="Running script">
    <div class="row tight">
      <span class="dot" :class="{ live: run.current.value, bad: ended?.bad || run.problem.value }" />
      <div class="grow">
        <p v-if="run.problem.value" class="bad anywhere" role="alert">{{ run.problem.value.replace("ADMIN: ", "") }}</p>
        <template v-else>
          <p class="cut"><b>{{ run.last.value?.name }}</b></p>
          <p v-if="run.current.value" class="soft cut">{{ run.step.value || "Starting…" }}</p>
          <p v-else-if="ended" :class="ended.bad ? 'bad' : 'good'" class="anywhere">{{ ended.text }}</p>
        </template>
      </div>
      <button v-if="run.needsAdmin.value" class="main" @click="run.restartAsAdmin()"><ShieldCheck />Restart as administrator</button>
      <button v-if="!run.problem.value && run.lines.value.length" class="icon" :title="open ? 'Hide log' : 'Log'" aria-label="Log" :aria-expanded="open" @click="open = !open"><ScrollText /></button>
      <button v-if="run.current.value" class="main" :title="`Stop ${stopKey}`.trim()" aria-label="Stop" @click="run.stop()"><Square /><span v-if="stopKey" class="key">{{ stopKey }}</span></button>
      <button v-else class="icon" aria-label="Close" @click="run.dismiss()"><X /></button>
    </div>
    <p v-if="run.current.value && stopKeyProblem" class="warn">{{ stopKeyProblem }} Use the Stop button instead.</p>
    <ul v-if="run.problems.value.length" class="log">
      <li v-for="(p, i) in run.problems.value.filter((p) => !p.warning)" :key="i" class="bad">{{ p.file }} line {{ p.line }}: {{ p.message }}</li>
    </ul>
    <ol v-if="open && lines.length" ref="list" class="log num">
      <li v-for="l in lines" :key="l.id" :class="l.kind">
        <span class="soft">{{ time(l.at) }}</span>
        <RouterLink v-if="place(l.file, l.line)" :to="place(l.file, l.line)">{{ l.text }}</RouterLink>
        <span v-else>{{ l.text }}</span>
      </li>
    </ol>
  </section>
</template>

<style scoped>
.bar {
  display: grid;
  gap: 8px;
  padding: 10px 16px;
  border-top: 1px solid var(--line);
  background: var(--panel);
}
.bar p {
  max-height: 4.6em;
  overflow: auto;
}
.dot {
  flex: none;
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: var(--good);
}
.dot.live {
  background: var(--accent);
  animation: pulse 1.4s infinite;
}
.dot.bad {
  background: var(--bad);
}
@keyframes pulse {
  50% {
    opacity: 0.35;
  }
}
@media (prefers-reduced-motion: reduce) {
  .dot.live {
    animation: none;
  }
}
.key {
  padding: 0 6px;
  border: 1px solid currentColor;
  border-radius: 4px;
  font-size: 0.8em;
}
.log {
  max-height: 34vh;
  margin: 0;
  padding: 8px 10px;
  overflow: auto;
  border-radius: 8px;
  background: var(--sunk);
  font: 13px/1.55 var(--mono);
  list-style: none;
}
.log li > .soft {
  display: inline-block;
  min-width: 4.2em;
}
.log a {
  color: inherit;
  text-decoration-color: var(--line);
}
.log li.step {
  color: var(--soft);
}
.log li.end {
  color: var(--good);
}
.log li.bad {
  color: var(--bad);
}
</style>
