import { shallowRef } from "vue";
import type { AppInfo, Backend } from "./backend";

const backend = shallowRef<Backend | null>(null);
const info = shallowRef<AppInfo | null>(null);

/** Set once, before any page shows. */
export function startApp(b: Backend, i: AppInfo) {
  backend.value = b;
  info.value = i;
}
export const useBackend = (): Backend => backend.value!;
export const useInfo = (): AppInfo => info.value!;
export const onPc = (): boolean => info.value?.platform === "windows";

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** "20261125-150312", in local time. */
export function stamp(d = new Date()): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
}

export const when = (t: number) => new Date(t).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });

/** Runs the newest call after a quiet moment. */
export function debounce<A extends unknown[]>(ms: number, f: (...a: A) => void) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let waiting: A | undefined;
  const run = () => {
    const a = waiting;
    clearTimeout(timer);
    waiting = undefined;
    if (a) f(...a);
  };
  return Object.assign(
    (...a: A) => {
      waiting = a;
      clearTimeout(timer);
      timer = setTimeout(run, ms);
    },
    {
      /** Does it now if something is waiting. */
      flush: run,
      cancel: () => {
        clearTimeout(timer);
        waiting = undefined;
      },
    },
  );
}
