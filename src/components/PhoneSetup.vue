<script setup lang="ts">
import { HandCoins, Settings } from "lucide-vue-next";
// The phone's permissions. Always shown, with a tick for each part that is done.
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { errorText, useBackend } from "../lib/app";
import type { PhoneStatus } from "../lib/backend";

const emit = defineEmits<{ changed: [] }>();
const b = useBackend();
const status = shallowRef<PhoneStatus | null>(null);
const problem = ref("");
const note = ref("");
const ready = computed(() => status.value?.filesAllowed && status.value.serviceOn);

async function refresh() {
  try {
    const before = status.value?.filesAllowed;
    status.value = await b.phoneStatus();
    // The games folder is another one once files are allowed.
    if (before !== undefined && before !== status.value.filesAllowed) emit("changed");
  } catch (e) {
    problem.value = errorText(e);
  }
}
const open = (page: "files" | "service" | "app") => b.openSettings(page).catch((e) => (problem.value = errorText(e)));
async function showButton() {
  try {
    await b.showButton();
    note.value = "The floating button is showing.";
  } catch (e) {
    problem.value = errorText(e);
  }
}
// Coming back from Android's settings.
const onShow = () => document.visibilityState === "visible" && refresh();
onMounted(() => {
  document.addEventListener("visibilitychange", onShow);
  window.addEventListener("focus", onShow);
  refresh();
});
onBeforeUnmount(() => {
  document.removeEventListener("visibilitychange", onShow);
  window.removeEventListener("focus", onShow);
});
</script>

<template>
  <section v-if="status" class="card">
    <h2>Set up this phone</h2>
    <div class="item">
      <span :class="status.filesAllowed ? 'good' : 'warn'">{{ status.filesAllowed ? "✓" : "○" }}</span>
      <span>File access<br /><span class="soft">Keeps games in a normal folder you can open.</span></span>
      <button :class="{ main: !status.filesAllowed }" @click="open('files')">{{ status.filesAllowed ? "Settings" : "Allow" }}</button>
    </div>
    <div class="item">
      <span :class="status.serviceOn ? 'good' : 'warn'">{{ status.serviceOn ? "✓" : "○" }}</span>
      <span>AgentZero service<br /><span class="soft">Takes screenshots and taps. Turn it on under Accessibility, installed apps.</span></span>
      <button :class="{ main: !status.serviceOn }" @click="open('service')">{{ status.serviceOn ? "Settings" : "Turn on" }}</button>
    </div>
    <details v-if="!status.serviceOn">
      <summary>Android says "Restricted setting"?</summary>
      <p class="soft">Try to turn the service on once, so Android shows that message. Then open App info, press the ⋮ menu at the top right and choose Allow restricted settings. After that, turn the service on again.</p>
      <button @click="open('app')"><Settings />Open App info</button>
    </details>
    <div v-if="ready" class="row">
      <button @click="showButton"><HandCoins />Show floating button</button>
      <span class="soft" aria-live="polite">{{ note }}</span>
    </div>
    <p v-if="problem" class="bad" role="alert">{{ problem }}</p>
  </section>
</template>

<style scoped>
.item {
  display: grid;
  grid-template-columns: 20px 1fr auto;
  gap: 10px;
  align-items: center;
}
summary {
  min-height: 32px;
  cursor: pointer;
}
details p {
  margin: 6px 0 10px;
}
</style>
