// Edits a game's file (game.yaml) without losing comments.
import { YAMLMap, YAMLSeq, isMap, isSeq, parseDocument } from "yaml";
import type { PcTarget } from "./backend";
import type { Rect } from "./geometry";

export interface GameTargets {
  pc: PcTarget | null;
  phone: { app: string } | null;
}
export type Place = Record<string, number>;

function open(text: string) {
  const doc = parseDocument(text);
  if (doc.errors.length) throw `game.yaml can't be read (line ${doc.errors[0].linePos?.[0].line ?? 1}). Fix it first.`;
  if (!isMap(doc.contents)) doc.contents = new YAMLMap() as never;
  return doc;
}
type Doc = ReturnType<typeof open>;
const save = (doc: Doc) => doc.toString({ lineWidth: 0 });

function targets(doc: Doc, t: GameTargets) {
  const flow = (v: object) => doc.createNode(v, { flow: true });
  const drop = (key: string) => isMap(doc.get("run_on", true)) && doc.deleteIn(["run_on", key]);
  if (t.pc) {
    const { exe, title, click } = t.pc;
    doc.setIn(["run_on", "pc"], flow({ exe, ...(title ? { title } : {}), ...(click !== "normal" ? { click } : {}) }));
  } else drop("pc");
  if (t.phone) doc.setIn(["run_on", "phone"], flow({ app: t.phone.app }));
  else drop("phone");
  const runOn = doc.get("run_on", true);
  if (isMap(runOn) && !runOn.items.length) doc.delete("run_on");
}

export function newGame(name: string, t: GameTargets): string {
  const doc = open("format: 1\n");
  doc.set("name", name);
  targets(doc, t);
  return save(doc);
}

export function editGame(text: string, name: string, t: GameTargets): string {
  const doc = open(text);
  doc.set("name", name);
  targets(doc, t);
  return save(doc);
}

/** The section, created as a spread-out map when it is missing. */
function section(doc: Doc, key: string): YAMLMap {
  const m = doc.get(key, true) as unknown;
  if (isMap(m)) {
    (m as YAMLMap).flow = false;
    return m as YAMLMap;
  }
  const map = new YAMLMap();
  doc.set(key, map);
  return map;
}

/** Adds a point or area. With `append` it becomes the next item of a list. */
export function setPlace(text: string, kind: "points" | "areas", name: string, place: Place, append: boolean): string {
  const doc = open(text);
  const map = section(doc, kind);
  const node = doc.createNode(place, { flow: true });
  const before = map.get(name, true) as unknown;
  if (append && before !== undefined) {
    let seq: YAMLSeq;
    if (isSeq(before) && !before.items.every((x) => typeof (x as { value?: unknown }).value === "number")) seq = before as YAMLSeq;
    else {
      seq = new YAMLSeq();
      seq.items.push(before);
      map.set(name, seq);
    }
    seq.flow = false;
    seq.items.push(node);
  } else map.set(name, node);
  return save(doc);
}

export function removePlace(text: string, kind: "points" | "areas", name: string): string {
  const doc = open(text);
  doc.deleteIn([kind, name]);
  const map = doc.get(kind, true);
  if (isMap(map) && !map.items.length) doc.delete(kind);
  return save(doc);
}

/** Where to look for an image. Null: anywhere. Other settings of the image stay. */
export function setImageArea(text: string, image: string, area: Place | null): string {
  const doc = open(text);
  if (area) {
    const map = section(doc, "images");
    let one = map.get(image, true) as unknown;
    if (!isMap(one)) {
      one = new YAMLMap();
      (one as YAMLMap).flow = true;
      map.set(image, one);
    }
    (one as YAMLMap).set("in", doc.createNode(area, { flow: true }));
  } else if (doc.hasIn(["images", image])) {
    doc.deleteIn(["images", image, "in"]);
    const one = doc.getIn(["images", image], true);
    if (isMap(one) && !one.items.length) doc.deleteIn(["images", image]);
    const all = doc.get("images", true);
    if (isMap(all) && !all.items.length) doc.delete("images");
  }
  return save(doc);
}

export interface PlaceEntry {
  name: string;
  /** Number of places: 0 for a single one. */
  count: number;
}
export function places(text: string, kind: "points" | "areas"): PlaceEntry[] {
  const doc = open(text);
  const map = doc.get(kind, true) as unknown;
  if (!isMap(map)) return [];
  return map.items.map((p) => {
    const v = p.value as unknown;
    const list = isSeq(v) && !v.items.every((x) => typeof (x as { value?: unknown }).value === "number");
    return { name: String((p.key as { value?: unknown })?.value ?? p.key), count: list ? (v as YAMLSeq).items.length : 0 };
  });
}

/** Chooses the edge that something most likely sticks to on wider or narrower screens. */
function along(from: number, len: number, size: number, start: string, end: string, mid: string): Place {
  const centre = from + len / 2;
  if (centre < size / 3) return { [start]: Math.round(from) };
  if (centre > (size * 2) / 3) return { [end]: Math.round(size - from - len) };
  return { [mid]: Math.round(centre - size / 2) };
}

/** A point in work-size units, measured from the nearest edges. */
export function pointPlace(x: number, y: number, w: number, h: number): Place {
  return { ...along(x, 0, w, "left", "right", "center"), ...along(y, 0, h, "top", "bottom", "middle") };
}
export function areaPlace(r: Rect, w: number, h: number): Place {
  return { ...along(r.x, r.w, w, "left", "right", "center"), ...along(r.y, r.h, h, "top", "bottom", "middle"), width: Math.round(r.w), height: Math.round(r.h) };
}
/** The neighbourhood of an image, for looking only where it was found. */
export function nearPlace(r: Rect, w: number, h: number, margin = 48): Place {
  const x = Math.max(r.x - margin, 0);
  const y = Math.max(r.y - margin, 0);
  return areaPlace({ x, y, w: Math.min(r.x + r.w + margin, w) - x, h: Math.min(r.y + r.h + margin, h) - y }, w, h);
}

/** Names that scripts can use without quotes. */
export function nameProblem(name: string): string {
  if (!name) return "";
  return /^[a-z_][a-z0-9_]{0,39}$/.test(name) ? "" : "Use small letters, digits and _, starting with a letter.";
}
/** A usable name made from what someone typed. */
export function asName(text: string): string {
  return text.toLowerCase().trim().replace(/[^a-z0-9_]+/g, "_").replace(/^([0-9])/, "_$1").replace(/^_+(?=[a-z])|_+$/g, "").slice(0, 40);
}
