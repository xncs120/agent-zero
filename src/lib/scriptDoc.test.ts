import { describe, expect, it } from "vitest";
import type { Vocabulary } from "./backend";
import { type ListRef, ScriptView, asList, asValue, docText, listText, newStep, openDoc, summary } from "./scriptDoc";
import steps from "./steps.mock.json";

const words: Vocabulary = {
  images: ["attack", "result", "start"],
  points: [{ name: "skill", shape: [3, 3] }],
  areas: [{ name: "card", shape: [5] }],
  scripts: [],
  steps: steps as never,
  functions: [],
};
const view = (text: string) => new ScriptView(openDoc(text), words);
const STEPS: ListRef = { kind: "list", path: ["steps"] };
const out = (v: ScriptView) => docText(v.open.doc);
/** Applies a change and returns the new text; what comes out must be readable again. */
function change(text: string, f: (v: ScriptView) => void): string {
  const v = view(text);
  f(v);
  const t = out(v);
  expect(openDoc(t).error, t).toBeNull();
  return t;
}

const FARM = `# My farm
name: Farm   # shown in the list
ask:
  runs: { type: number, default: 5 } # how often

steps:
  # --- first wave ---
  - tap: start # go
  - wait: 1

  # again and again
  - repeat: runs # more to do
    do:
      - tap: attack
      - wait_for: result
  - repeat: 2
    stop: "Done: all of it"
  - key: v
`;
const NAMES = ["tap", "wait", "repeat", "repeat", "key"];
const names = (t: string) => view(t).steps(STEPS).map((s) => s.name);

describe("reading", () => {
  it("shows every kind of step", () => {
    const v = view(FARM);
    const s = v.steps(STEPS);
    expect(s.map((x) => x.name)).toEqual(NAMES);
    expect(s.map((x) => x.line)).toEqual([8, 9, 12, 16, 18]);
    expect(s[0].main).toBe("start");
    expect(summary(s[1])).toBe("1");
    expect(s[4].main).toBe("v");
    expect(s[4].extras).toEqual({});
    expect(v.name).toBe("Farm");
  });
  it("looks into lists and inline steps", () => {
    const v = view(FARM);
    const [, , many, once] = v.steps(STEPS);
    expect(v.steps(v.body(many)).map((s) => [s.name, s.main])).toEqual([["tap", "attack"], ["wait_for", "result"]]);
    expect(v.steps(v.body(once)).map((s) => [s.name, s.main])).toEqual([["stop", "Done: all of it"]]);
  });
  it("copes with broken and unknown steps", () => {
    const v = view("steps:\n  - tapp: x\n  -\n  - 5\n  - [1]\n");
    expect(v.steps(STEPS).map((s) => [s.name, s.spec])).toEqual([["tapp", null], ["", null], ["5", null], ["", null]]);
    expect(view("").steps(STEPS)).toEqual([]);
    expect(view("steps: 5\n").steps(STEPS)).toEqual([]);
  });
});

describe("changing", () => {
  it("changes one line and keeps everything else, comments included", () => {
    const t = change(FARM, (v) => v.setMain(v.steps(STEPS)[0], "attack"));
    expect(t).toContain("- tap: attack # go");
    for (const c of ["# My farm", "# shown in the list", "# how often", "# --- first wave ---", "# again and again", "# more to do"]) expect(t).toContain(c);
    expect(t).toContain('stop: "Done: all of it"');
    expect(t.split("\n").length).toBe(FARM.split("\n").length);
  });
  it("adds, changes and removes settings", () => {
    let t = change(FARM, (v) => v.setExtra(v.steps(STEPS)[0], "timeout", 20));
    expect(t).toContain("- tap: start # go\n    timeout: 20\n");
    t = change(t, (v) => v.setExtra(v.steps(STEPS)[0], "timeout", "=n + 1"));
    expect(t).toContain("timeout: =n + 1");
    t = change(t, (v) => v.setExtra(v.steps(STEPS)[0], "timeout", ""));
    expect(t).not.toContain("timeout");
  });
  it("adds steps anywhere, also into empty places", () => {
    let t = change("name: x\nsteps: []\n", (v) => v.insert(STEPS, 0, { wait: 1 }));
    expect(t).toBe("name: x\nsteps:\n  - wait: 1\n");
    t = change("", (v) => v.insert(STEPS, 0, { wait: 2 }));
    expect(t).toBe("steps:\n  - wait: 2\n");
    t = change(t, (v) => v.insert(STEPS, 1, newStep("repeat", words)));
    t = change(t, (v) => v.insert(v.body(v.steps(STEPS)[1]), 0, { tap: "attack" }));
    expect(t).toBe("steps:\n  - wait: 2\n  - repeat: 3\n    do:\n      - tap: attack\n");
  });
  it("turns an inline step into a list when a second one joins", () => {
    const t = change("steps:\n  - repeat: 2\n    stop: x\n", (v) => v.insert(v.body(v.steps(STEPS)[0]), 0, { wait: 3 }));
    expect(t).toBe("steps:\n  - repeat: 2\n    do:\n      - wait: 3\n      - stop: x\n");
  });
  it("edits an inline step in place", () => {
    const t = change(FARM, (v) => v.setMain(v.steps(v.body(v.steps(STEPS)[3]))[0], "Bye"));
    expect(t).toContain('- repeat: 2\n    stop: "Bye"');
    const u = change(FARM, (v) => v.remove(v.body(v.steps(STEPS)[3]), 0));
    expect(u).toContain("  - repeat: 2\n  - key: v");
  });
  it("moves steps with their comments, within and between lists", () => {
    const t = change(FARM, (v) => v.move(STEPS, 0, STEPS, 2));
    expect(names(t)).toEqual(["wait", "repeat", "tap", "repeat", "key"]);
    expect(t).toContain("- tap: start # go");
    // From before a list into that list: the path of the target shifts, the step must still land there.
    const u = change(FARM, (v) => v.move(STEPS, 0, v.body(v.steps(STEPS)[2]), 1));
    const v2 = view(u);
    expect(v2.steps(v2.body(v2.steps(STEPS)[1])).map((s) => [s.name, s.main])).toEqual([["tap", "attack"], ["tap", "start"], ["wait_for", "result"]]);
    // Out of an inline place.
    const w = change(FARM, (v) => v.move(v.body(v.steps(STEPS)[3]), 0, STEPS, 0));
    expect(names(w)).toEqual(["stop", ...NAMES]);
    // Into an inline place: it becomes a list holding both.
    const x = change(FARM, (v) => v.move(STEPS, 0, v.body(v.steps(STEPS)[3]), 1));
    const v3 = view(x);
    expect(names(x)).toEqual(["wait", "repeat", "repeat", "key"]);
    expect(v3.steps(v3.body(v3.steps(STEPS)[2])).map((s) => s.name)).toEqual(["stop", "tap"]);
  });
  it("duplicates steps", () => {
    const t = change(FARM, (v) => v.duplicate(STEPS, 2));
    expect(names(t)).toEqual(["tap", "wait", "repeat", "repeat", "repeat", "key"]);
    expect(t.match(/# again and again/g)?.length).toBe(1);
  });
  it("edits the script's own settings in the usual order", () => {
    let t = change("steps:\n  - wait: 1\n", (v) => v.setTop("name", "Hello"));
    t = change(t, (v) => v.setTop("limit", 60));
    t = change(t, (v) => v.setEntry("ask", "runs", { type: "number", default: 3 }));
    expect(t).toBe("name: Hello\nask:\n  runs: { type: number, default: 3 }\nlimit: 60\nsteps:\n  - wait: 1\n");
    t = change(t, (v) => v.setEntry("ask", "runs", { type: "number", default: 4, title: "How many?" }));
    expect(t).toContain("runs: { type: number, default: 4, title: How many? }");
    t = change(t, (v) => v.renameEntry("ask", "runs", "times"));
    t = change(t, (v) => v.setTop("limit", ""));
    expect(t).toBe("name: Hello\nask:\n  times: { type: number, default: 4, title: How many? }\nsteps:\n  - wait: 1\n");
    expect(change(FARM, (v) => v.setTop("name", "New"))).toContain("name: New # shown in the list");
  });
});

describe("values", () => {
  it("reads what people type", () => {
    expect(["3", "-1.5", "true", "=n", "v", "3x"].map(asValue)).toEqual([3, -1.5, true, "=n", "v", "3x"]);
    expect(asList("1, 2, =n")).toEqual([1, 2, "=n"]);
    expect(asList("[weak, buster], arts")).toEqual([["weak", "buster"], "arts"]);
    expect(asList("")).toEqual([]);
    expect(asList("[")).toBeNull();
    expect(listText([["weak", "buster"], "arts", 3])).toBe("[weak, buster], arts, 3");
    expect(asList(listText(["a, b", "c"]))).toEqual(["a, b", "c"]);
  });
  it("offers a sensible start for every step", () => {
    for (const s of words.steps) {
      const t = change("steps: []\n", (v) => v.insert(STEPS, 0, newStep(s.name, words)));
      expect(view(t).steps(STEPS)[0].name, t).toBe(s.name);
    }
  });
});
