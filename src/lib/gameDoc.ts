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

/** Where to look for an image: near a place, in an area (its name), or anywhere (null). Other settings of the image stay. */
export function setImageArea(text: string, image: string, area: Place | string | null): string {
  const doc = open(text);
  if (area) {
    const map = section(doc, "images");
    let one = map.get(image, true) as unknown;
    if (!isMap(one)) {
      one = new YAMLMap();
      (one as YAMLMap).flow = true;
      map.set(image, one);
    }
    (one as YAMLMap).set("in", typeof area === "string" ? area : doc.createNode(area, { flow: true }));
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
  /** A single place, measured from its edges. Null for lists. */
  place: Place | null;
}
/** A single point or area as edges and sizes: [x, y] and [x, y, width, height] are from the left and top. */
function asPlace(v: unknown): Place | null {
  if (Array.isArray(v)) {
    if (!v.every((x) => typeof x === "number")) return null;
    const [left, top, width, height] = v as number[];
    return v.length === 2 ? { left, top } : v.length === 4 ? { left, top, width, height } : null;
  }
  if (v && typeof v === "object" && Object.values(v).every((x) => typeof x === "number")) return { ...(v as Place) };
  return null;
}
export function places(text: string, kind: "points" | "areas"): PlaceEntry[] {
  const doc = open(text);
  const map = doc.get(kind, true) as unknown;
  if (!isMap(map)) return [];
  return map.items.map((p) => {
    const v = p.value as unknown;
    const list = isSeq(v) && !v.items.every((x) => typeof (x as { value?: unknown }).value === "number");
    const js = (v as { toJSON?: () => unknown })?.toJSON?.() ?? (v as { value?: unknown })?.value;
    return { name: String((p.key as { value?: unknown })?.value ?? p.key), count: list ? (v as YAMLSeq).items.length : 0, place: list ? null : asPlace(js) };
  });
}

/** Where each image is looked for: the name of an area, or a place near where it was cut. Missing: anywhere. */
export function imageLooks(text: string): Record<string, Place | string> {
  const images = (open(text).toJS() as { images?: Record<string, { in?: unknown } | null> } | null)?.images ?? {};
  const out: Record<string, Place | string> = {};
  for (const [name, v] of Object.entries(images)) {
    const where = v?.in;
    const place = typeof where === "string" ? where : asPlace(where);
    if (place) out[name] = place;
  }
  return out;
}

/** A place in words: "left 120, top 300, 200 × 80". */
export function placeText(p: Place): string {
  const parts = Object.entries(p)
    .filter(([k]) => k !== "width" && k !== "height")
    .map(([k, v]) => `${k} ${v}`);
  if (p.width !== undefined && p.height !== undefined) parts.push(`${p.width} × ${p.height}`);
  return parts.join(", ");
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
