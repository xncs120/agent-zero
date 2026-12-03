<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { RouterView, useRoute } from "vue-router";
import RunBar from "./components/RunBar.vue";
import { errorText, startApp, useInfo } from "./lib/app";
import { loadBackend } from "./lib/backend";
import { startRunWatch } from "./lib/run";

const ready = ref(false);
const problem = ref("");
const route = useRoute();

/** The way back to where one came from. */
const up = computed(() => {
  const p = route.path;
  if (p === "/") return null;
  const game = /^\/game\/[^/]+/.exec(p)?.[0];
  return game && game !== p ? { to: game, text: "Scripts" } : { to: "/", text: "Games" };
});

onMounted(async () => {
  try {
    const b = await loadBackend();
    startApp(b, await b.appInfo());
    await startRunWatch(b);
    ready.value = true;
  } catch (e) {
    problem.value = errorText(e);
  }
});
</script>

<template>
  <header class="app">
    <RouterLink v-if="up" :to="up.to" class="up">‹ {{ up.text }}</RouterLink>
    <span v-else class="brand">Agent Zero</span>
    <span v-if="ready" class="soft">{{ useInfo().version }}</span>
  </header>
  <main>
    <p v-if="problem" class="note bad" role="alert">The app could not start: {{ problem }}</p>
    <RouterView v-if="ready" />
  </main>
  <RunBar v-if="ready" />
</template>

<style>
#app {
  display: flex;
  flex-direction: column;
}
header.app {
  display: flex;
  gap: 10px;
  align-items: baseline;
  justify-content: space-between;
  padding: 8px 12px 4px;
}
.brand {
  font-weight: 700;
  letter-spacing: -0.01em;
}
.up {
  padding: 4px 0;
  color: var(--accent);
  font-weight: 600;
  text-decoration: none;
}
main {
  flex: 1;
  min-height: 0;
  padding: 4px 12px 16px;
  overflow: auto;
}
</style>
