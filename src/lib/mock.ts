// A pretend backend for working on the screens in a plain browser.
// Open with ?platform=android for the phone, and &state=new for a fresh install.
import { parse } from "yaml";
import type { AskInfo, Backend, GameInfo, Problem, RunMessage, Vocabulary } from "./backend";
import { places } from "./gameDoc";
import type { Rect } from "./geometry";
import steps from "./steps.mock.json";

const params = new URLSearchParams(location.search);
const phone = params.get("platform") === "android";
const fresh = params.get("state") === "new";
const size = phone ? { w: 2480, h: 1116 } : { w: 1920, h: 1080 };
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

const FARM = `# Repeats a battle until the wanted number is reached.
name: Repeat a battle
ask:
  battles: { type: number, default: 6, title: How many battles?, min: 1 }

steps:
  - tap: start
  - repeat: battles
    do:
      - wait_for: [fight_again, victory]
        timeout: 300
      - tap: fight_again # once more
`;
const files: Record<string, Record<string, string>> = fresh
  ? {}
  : {
      "star-rail": {
        "game.yaml":
          "format: 1\nname: Star Rail\nrun_on:\n  pc: { exe: StarRail.exe }\npoints:\n  next: { right: 100, bottom: 40 }\n  menu: [40, 40]\n  skill: [[100, 600], [200, 600], [300, 600]]\nareas:\n  card: [[60, 90, 210, 300], [310, 90, 210, 300]]\n  wave: [820, 10, 40, 30]\n  bottom_bar: { center: 0, bottom: 0, width: 900, height: 120 }\nimages:\n  start: { in: { right: 60, bottom: 40, width: 400, height: 200 } }\n  victory: { in: wave }\n",
        "farm.yaml": FARM,
        "broken.yaml": "name: Has a mistake\nsteps:\n  - tapp: start\n  - skill: { who: 4 }\n",
      },
      fgo: { "game.yaml": "format: 1\nname: FGO\nrun_on:\n  phone: { app: com.aniplex.fategrandorder.en }\n" },
    };
const pictures: Record<string, string[]> = fresh ? {} : { "star-rail": ["auto_off", "fight_again", "start", "victory"], fgo: ["attack"] };
const shots = fresh ? [] : [{ name: "20261125-150312.png", time: Date.now() - 60_000, bytes: 1_800_000 }];
let versions = 0;
const version: Record<string, string> = {};
const key = (g: string, f: string) => `${g}/${f}`;
const listeners = new Set<(m: RunMessage) => void>();
let running: { id: string; stop: boolean } | null = null;

async function picture(w: number, h: number, draw: (c: CanvasRenderingContext2D) => void): Promise<ArrayBuffer> {
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  draw(canvas.getContext("2d")!);
  const blob = await new Promise<Blob>((done) => canvas.toBlob((b) => done(b!), "image/png"));
  return blob.arrayBuffer();
}
function screen(c: CanvasRenderingContext2D) {
  const sky = c.createLinearGradient(0, 0, 0, size.h);
  sky.addColorStop(0, "#28405c");
  sky.addColorStop(1, "#7a5b52");
  c.fillStyle = sky;
  c.fillRect(0, 0, size.w, size.h);
  for (let i = 0; i < 3; i++) {
    c.fillStyle = ["#b5534b", "#4b8f78", "#5566a5"][i];
    c.fillRect(260 + i * 380, 360, 250, 420);
  }
  c.fillStyle = "#f2b84b";
  c.fillRect(size.w - 420, size.h - 190, 300, 110);
  c.fillStyle = "#1c2b33";
  c.font = "bold 54px sans-serif";
  c.textAlign = "center";
  c.textBaseline = "middle";
  c.fillText("Attack", size.w - 270, size.h - 135);
}
function label(c: CanvasRenderingContext2D, name: string) {
  c.fillStyle = "#f2b84b";
  c.fillRect(0, 0, 200, 72);
  c.fillStyle = "#1c2b33";
  c.font = "bold 26px sans-serif";
  c.textAlign = "center";
  c.textBaseline = "middle";
  c.fillText(name, 100, 37);
}
const safe = (t: string) => {
  try {
    return parse(t) ?? {};
  } catch {
    return {};
  }
};
function asks(text: string): AskInfo[] {
  return Object.entries((safe(text).ask ?? {}) as Record<string, Record<string, unknown>>).map(([name, e]) => ({
    name,
    title: String(e.title ?? name),
    kind: e.type as AskInfo["kind"],
    default: e.default ?? null,
    optional: false,
    min: (e.min as number) ?? null,
    max: null,
    options: (e.options as string[]) ?? [],
  }));
}
/** Only the most obvious mistakes: the real checks live in the app. */
function check(g: string, file: string, text: string): Problem[] {
  const out: Problem[] = [];
  const words = vocabulary(g);
  text.split("\n").forEach((l, i) => {
    const m = /^\s*- ([a-z_]+):/.exec(l);
    if (m && !words.steps.some((s) => s.name === m[1])) out.push({ file, line: i + 1, message: `There is no step called '${m[1]}'.${m[1] === "tapp" ? " Did you mean 'tap'?" : ""}`, warning: false });
  });
  return out;
}
function vocabulary(g: string): Vocabulary {
  const game = files[g]["game.yaml"];
  const shape = (kind: "points" | "areas") => places(game, kind).map((p) => ({ name: p.name, shape: p.count ? [p.count] : [] }));
  return {
    images: pictures[g] ?? [],
    points: shape("points"),
    areas: shape("areas"),
    scripts: scriptsOf(g).map((f) => f.replace(".yaml", "")),
    steps: steps as never,
    functions: [],
  };
}
const scriptsOf = (g: string) => Object.keys(files[g]).filter((f) => f !== "game.yaml");
const info = (id: string): GameInfo => {
  const g = safe(files[id]["game.yaml"]);
  const pc = g.run_on?.pc;
  return { id, name: g.name ?? id, pc: pc ? { exe: pc.exe, title: pc.title ?? null, click: pc.click ?? "normal" } : null, phone: g.run_on?.phone ?? null, scripts: scriptsOf(id).length, images: pictures[id]?.length ?? 0, problems: 0 };
};

export const mock: Backend = {
  appInfo: async () => ({ platform: phone ? "android" : "windows", version: "0.2.0", folder: phone ? "/storage/emulated/0/AgentZero" : "C:\\Users\\me\\Documents\\AgentZero" }),
  openFolder: async () => {},
  listGames: async () => Object.keys(files).map(info),
  async addGame(name, text) {
    const id = name.toLowerCase().replace(/[^a-z0-9]+/g, "-") || "game";
    files[id] = { "game.yaml": text };
    pictures[id] = [];
    return id;
  },
  async deleteGame(game) {
    delete files[game];
  },
  readFile: async (g, f) => ({ text: files[g][f] ?? "", version: (version[key(g, f)] ??= "0") }),
  async writeFile(g, f, text, v) {
    if ((version[key(g, f)] ?? "0") !== v) throw `CHANGED: ${f}`;
    files[g][f] = text;
    version[key(g, f)] = String(++versions);
    return { text, version: version[key(g, f)] };
  },
  listScripts: async (g) => scriptsOf(g).map((file) => ({ file, name: safe(files[g][file]).name ?? file, time: Date.now() - 3600_000, problems: check(g, file, files[g][file]).length, asks: asks(files[g][file]) })),
  async addScript(g, name, text) {
    const f = `${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}.yaml`;
    files[g][f] = text;
    return f;
  },
  async renameScript(g, f, to) {
    const t = to.trim().endsWith(".yaml") ? to.trim() : `${to.trim()}.yaml`;
    if (!/^[A-Za-z0-9_.-]+\.yaml$/.test(t) || t.startsWith(".")) throw "Use letters, digits, - and _ for the file name.";
    if (t === f) return t;
    if (t === "game.yaml" || files[g][t] !== undefined) throw `There is already a script called '${t}'.`;
    files[g][t] = files[g][f];
    delete files[g][f];
    const from = f.replace(/\.yaml$/, ""), name = t.replace(/\.yaml$/, "");
    for (const k of Object.keys(files[g])) files[g][k] = files[g][k].replace(new RegExp(`^(\\s*-?\\s*run:\\s*)${from}\\b`, "gm"), `$1${name}`);
    return t;
  },
  async deleteScript(g, f) {
    delete files[g][f];
  },
  async renamePlace(g, from, to) {
    await wait(150);
    const v = vocabulary(g);
    if (to === from) return { files: [], skipped: [] };
    if (!/^[a-z_][a-z0-9_]{0,39}$/.test(to)) throw `'${to}' can't be used as a name. Use small letters, digits and _, starting with a letter.`;
    if ([...v.images, ...v.points.map((p) => p.name), ...v.areas.map((p) => p.name)].includes(to)) throw `'${to}' is already used. Choose another name.`;
    // Roughly what the app does: whole words, not in comments, not function calls.
    const word = new RegExp(`(?<![\\w.])${from}(?![\\w(])`, "g");
    const changed: string[] = [];
    for (const f of Object.keys(files[g])) {
      const t = files[g][f]
        .split("\n")
        .map((l) => {
          const c = l.search(/(^|\s)#/);
          return c < 0 ? l.replace(word, to) : l.slice(0, c).replace(word, to) + l.slice(c);
        })
        .join("\n");
      if (t === files[g][f]) continue;
      files[g][f] = t;
      version[key(g, f)] = String(++versions);
      changed.push(f);
    }
    pictures[g] = (pictures[g] ?? []).map((n) => (n === from ? to : n)).sort();
    return { files: changed, skipped: [] };
  },
  checkScript: async (g, f, t) => check(g, f, t),
  vocabulary: async (g) => vocabulary(g),
  listImages: async (g) => (pictures[g] ?? []).map((name) => ({ name, width: 200, height: 72, near: !!safe(files[g]["game.yaml"]).images?.[name]?.in, shot: true })),
  // "start" is square, like many buttons, to show how tall pictures fit.
  readImage: (_g, n) => (n === "start" ? picture(96, 96, (c) => label(c, n)) : picture(200, 72, (c) => label(c, n))),
  readSource: () => picture(size.w, size.h, screen),
  async saveImage(g, name, _shot, rect) {
    await wait(100);
    if (rect.w < 12 || rect.h < 12) throw "This area is too small. Make the box bigger.";
    pictures[g] = [...new Set([...(pictures[g] ?? []), name])].sort();
    return [rect.w, rect.h];
  },
  async deleteImage(g, n) {
    pictures[g] = pictures[g].filter((x) => x !== n);
  },
  listShots: async () => [...shots],
  readShot: () => picture(size.w, size.h, screen),
  deleteShot: async (_g, name) => {
    shots.splice(shots.findIndex((s) => s.name === name), 1);
  },
  async toWork(width, height, r: Rect) {
    const k = 720 / Math.min(width, height);
    const s = (v: number) => Math.round(v * k);
    return [{ x: s(r.x), y: s(r.y), w: Math.max(s(r.w), 1), h: Math.max(s(r.h), 1) }, s(width), s(height)];
  },
  pcStatus: async () => ({ elevated: false, stopKey: "F10", stopKeyProblem: null }),
  listWindows: async () => [
    { id: 11, title: "Honkai: Star Rail", exe: "StarRail.exe", width: 1920, height: 1080, minimized: false, elevated: true },
    { id: 12, title: "Notes", exe: "notepad.exe", width: 900, height: 620, minimized: false, elevated: false },
  ],
  async takeShot(_g, _w, stamp) {
    await wait(150);
    shots.unshift({ name: `${stamp}.png`, time: Date.now(), bytes: 1 });
    return { name: `${stamp}.png`, width: size.w, height: size.h };
  },
  findNow: async () => ({ places: [{ score: 0.97, colour: 0.99, rect: { x: size.w - 420, y: size.h - 190, w: 300, h: 110 }, x: 0, y: 0 }], minScore: 0.8, minColour: 0.85, ms: 8, shot: { name: "find.png", width: size.w, height: size.h } }),
  async runScript(game, file, text, answers, stamp) {
    const t = text ?? files[game][file];
    const problems = check(game, file, t);
    if (problems.length) return { kind: "problems", problems };
    if (safe(t).name === "Admin") throw "ADMIN: The game runs as administrator, so Agent Zero must too.";
    const me = (running = { id: stamp, stop: false });
    const tell = (at: number, event: RunMessage["event"]) => listeners.forEach((l) => l({ run: stamp, at, event }));
    (async () => {
      const n = Number(answers.battles ?? 3);
      for (let i = 1; i <= n && !me.stop; i++) {
        await wait(350);
        tell(i * 31, { kind: "step", file, line: 12, text: "tap fight_again" });
      }
      tell(200, me.stop ? { kind: "stopped" } : { kind: "finished", text: "Finished" });
      running = null;
    })();
    return { kind: "ok", run: { id: stamp, game, file, name: safe(t).name ?? file } };
  },
  runStatus: async () => null,
  async stopRun() {
    if (running) running.stop = true;
  },
  restartAsAdmin: async () => {},
  async onRun(l) {
    listeners.add(l);
    return () => listeners.delete(l);
  },
  phoneStatus: async () => ({ folder: "/storage/emulated/0/AgentZero", filesAllowed: !fresh, serviceOn: !fresh, android: "15", device: "Pretend Phone" }),
  openSettings: async () => {},
  showButton: async () => {},
  listApps: async () => [
    { name: "FGO", app: "com.aniplex.fategrandorder.en" },
    { name: "Clock", app: "com.android.deskclock" },
  ],
};
