// The running script, shown on every page.
import { computed, ref, shallowRef, triggerRef } from "vue";
import { errorText, stamp } from "./app";
import type { Backend, Problem, RunEvent, RunInfo, RunMessage } from "./backend";

export interface RunLine {
  id: number;
  at: number;
  kind: "step" | "end" | "bad";
  text: string;
  /** Where it happened. */
  file?: string;
  line?: number;
}

const KEEP = 400;
const current = shallowRef<RunInfo | null>(null);
const last = shallowRef<RunInfo | null>(null);
const lines = shallowRef<RunLine[]>([]);
const step = ref("");
const end = shallowRef<RunEvent | null>(null);
const problem = ref("");
const problems = shallowRef<Problem[]>([]);
let backend: Backend;
let next = 0;

function add(line: Omit<RunLine, "id">) {
  lines.value.push({ ...line, id: next++ });
  if (lines.value.length > KEEP) lines.value.splice(0, lines.value.length - KEEP);
  triggerRef(lines);
}

/** Messages that came before Run had finished starting; one of them may be its first or last. */
const early: RunMessage[] = [];

function hear({ at, event }: RunMessage) {
  if (event.kind === "step") {
    step.value = event.text;
    add({ at, kind: "step", text: event.text, file: event.file, line: event.line });
  } else {
    const text = event.kind === "stopped" ? "Stopped." : event.text;
    add({ at, kind: event.kind === "failed" ? "bad" : "end", text, ...(event.kind === "failed" ? { file: event.file, line: event.line } : {}) });
    end.value = event;
    current.value = null;
  }
}

export async function startRunWatch(b: Backend) {
  backend = b;
  await b.onRun((m) => {
    if (m.run === current.value?.id || m.run === last.value?.id) return hear(m);
    early.push(m);
    if (early.length > 100) early.shift();
  });
  current.value = last.value = await b.runStatus();
  // On the phone the run goes on while the app is away; it may have ended meanwhile.
  document.addEventListener("visibilitychange", async () => {
    if (document.visibilityState !== "visible" || !current.value) return;
    const now = await b.runStatus().catch(() => current.value);
    if (!now || now.id !== current.value.id) current.value = null;
  });
}

/** Starts a script. True when it runs. */
async function start(game: string, file: string, answers: Record<string, unknown>, text: string | null = null): Promise<boolean> {
  problem.value = "";
  problems.value = [];
  try {
    const r = await backend.runScript(game, file, text, answers, stamp());
    if (r.kind === "problems") {
      problems.value = r.problems;
      problem.value = "The script has mistakes, so it did not start.";
      return false;
    }
    current.value = last.value = r.run;
    lines.value = [];
    step.value = "";
    end.value = null;
    const mine = early.filter((m) => m.run === r.run.id);
    early.length = 0;
    mine.forEach(hear);
    return true;
  } catch (e) {
    problem.value = errorText(e);
    return false;
  }
}

function dismiss() {
  last.value = null;
  end.value = null;
  problem.value = "";
  problems.value = [];
}

export function useRun() {
  return {
    current,
    last,
    lines,
    step,
    end,
    problem,
    problems,
    needsAdmin: computed(() => problem.value.startsWith("ADMIN:")),
    start,
    stop: () => backend.stopRun(),
    restartAsAdmin: () => backend.restartAsAdmin().catch((e) => (problem.value = errorText(e))),
    dismiss,
  };
}
