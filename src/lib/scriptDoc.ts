// Edits scripts as YAML documents, so that comments and formatting survive. Views are plain objects
// built fresh after every change; they point back into the document by path.
import { type Document, LineCounter, type Node, Scalar, YAMLMap, YAMLSeq, isMap, isScalar, isSeq, parse, parseDocument, stringify } from "yaml";
import type { StepSpec, Vocabulary } from "./backend";

export type Path = (string | number)[];
export type Doc = Document.Parsed;

export interface OpenDoc {
  doc: Doc;
  lines: LineCounter;
  error: { line: number; message: string } | null;
}

export function openDoc(text: string): OpenDoc {
  const lines = new LineCounter();
  const doc = parseDocument(text, { lineCounter: lines, keepSourceTokens: false });
  const first = doc.errors[0];
  return { doc, lines, error: first ? { line: first.linePos?.[0].line ?? 1, message: first.message.split("\n")[0] } : null };
}

export function docText(doc: Doc): string {
  const text = doc.toString({ lineWidth: 0 });
  return text === "{}\n" || text === "null\n" ? "" : text;
}

/** One step, as the editor shows it. */
export interface StepView {
  /** Where its map (or bare word) is in the document. */
  path: Path;
  line: number;
  name: string;
  spec: StepSpec | null;
  main: unknown;
  extras: Record<string, unknown>;
  /** Keys of the same map that belong to the step around it ("- repeat: 3" + "tap: x"). */
  foreign: string[];
  comment: string;
}

/** A place that holds steps. */
export type ListRef = { path: Path } & ({ kind: "list" } | { kind: "inline"; foreign: string[] });

const HOLDERS = ["repeat"];
const js = (n: unknown): unknown => (n && typeof n === "object" && "toJSON" in n ? (n as Node).toJSON() : n);

export class ScriptView {
  constructor(
    readonly open: OpenDoc,
    readonly words: Vocabulary,
  ) {}

  private node(path: Path): unknown {
    return path.length ? this.open.doc.getIn(path, true) : this.open.doc.contents;
  }
  lineOf(node: unknown): number {
    const range = (node as Node | null)?.range;
    return range ? this.open.lines.linePos(range[0]).line : 1;
  }
  private spec(name: string) {
    return this.words.steps.find((s) => s.name === name) ?? null;
  }

  // ---- reading
  get name(): string {
    return String(this.open.doc.get("name") ?? "");
  }

  /** The steps of a list. Nothing when it is missing or not a list. */
  steps(list: ListRef): StepView[] {
    if (list.kind === "inline") {
      const v = this.step(list.path, list.foreign);
      return v ? [v] : [];
    }
    const seq = this.node(list.path);
    if (!isSeq(seq)) return [];
    return seq.items.map((_, i) => this.step([...list.path, i], [])).filter((v) => v !== null);
  }

  private step(path: Path, foreign: string[]): StepView | null {
    const node = this.node(path);
    const comment = ((node as Node | null)?.commentBefore ?? "").trim();
    const base = { path, foreign, comment, line: this.lineOf(node) };
    if (isScalar(node)) {
      const name = String(node.value ?? "");
      return { ...base, name, spec: this.spec(name), main: null, extras: {} };
    }
    if (!isMap(node)) return { ...base, name: "", spec: null, main: null, extras: {} };
    const keys = node.items.map((p) => String(js(p.key))).filter((k) => !foreign.includes(k));
    const name = HOLDERS.find((h) => keys.includes(h)) ?? keys.find((k) => this.spec(k)) ?? keys[0] ?? "";
    const spec = this.spec(name);
    const extras: Record<string, unknown> = {};
    for (const e of spec?.extra ?? []) if (keys.includes(e.key)) extras[e.key] = js(node.get(e.key, true));
    const pair = node.items.find((p) => String(js(p.key)) === name);
    return { ...base, line: pair ? this.lineOf(pair.key) : base.line, name, spec, main: js(node.get(name, true)), extras };
  }

  /** Keys of a step's map that belong to the step itself, not to a step written next to it. */
  private own(v: StepView): string[] {
    return [...v.foreign, v.name, "do", ...(v.spec?.extra.map((e) => e.key) ?? [])];
  }

  /** Where the steps inside a step are. */
  body(v: StepView): ListRef {
    const map = this.node(v.path);
    if (isMap(map) && !map.has("do")) {
      const own = this.own(v);
      const inline = map.items.some((p) => !own.includes(String(js(p.key))));
      if (inline) return { kind: "inline", path: v.path, foreign: own };
    }
    return { kind: "list", path: [...v.path, "do"] };
  }
  // ---- changing
  private map(path: Path): YAMLMap {
    const node = this.node(path);
    if (isMap(node)) return node as YAMLMap;
    // A bare word like "- attack" becomes "- attack:".
    const map = new YAMLMap();
    if (isScalar(node)) {
      map.set(node.value, null);
      map.commentBefore = node.commentBefore;
      map.comment = node.comment;
    }
    if (path.length) this.open.doc.setIn(path, map);
    else this.open.doc.contents = map as never;
    return map;
  }
  private seq(path: Path): YAMLSeq {
    const node = this.node(path);
    if (isSeq(node)) {
      if (!node.items.length) (node as YAMLSeq).flow = false;
      return node as YAMLSeq;
    }
    const seq = new YAMLSeq();
    this.map(path.slice(0, -1)).set(path[path.length - 1], seq);
    return seq;
  }
  private value(v: unknown): unknown {
    return this.open.doc.createNode(v, { flow: true });
  }
  /** Changes a value and keeps the comment behind it. */
  private put(map: YAMLMap, key: string, v: unknown) {
    const before = map.get(key, true);
    const node = this.value(v) as Node;
    if (isScalar(before) && isScalar(node)) {
      node.comment = before.comment;
      node.commentBefore = before.commentBefore;
      // Keep quotes that the writer chose, where they still fit.
      if (typeof before.value === typeof node.value && before.value !== "") node.type = before.type === Scalar.BLOCK_LITERAL || before.type === Scalar.BLOCK_FOLDED ? undefined : before.type;
    }
    map.set(key, node);
  }

  setMain(v: StepView, value: unknown) {
    this.put(this.map(v.path), v.name, value);
  }
  setExtra(v: StepView, key: string, value: unknown) {
    const map = this.map(v.path);
    if (value === undefined || value === null || value === "") map.delete(key);
    else this.put(map, key, value);
  }
  /** Turns a step written next to its holder into a list, so that more steps fit. */
  private expand(list: ListRef): ListRef & { kind: "list" } {
    if (list.kind === "list") return list;
    const map = this.map(list.path);
    const inner = new YAMLMap();
    for (const p of [...map.items]) {
      if (!list.foreign.includes(String(js(p.key)))) {
        inner.items.push(p);
        map.items.splice(map.items.indexOf(p), 1);
      }
    }
    const seq = new YAMLSeq();
    seq.items.push(inner);
    map.items.push(this.open.doc.createPair("do", seq as never) as never);
    return { kind: "list", path: [...list.path, "do"] };
  }

  insert(list: ListRef, index: number, step: unknown) {
    const seq = this.seq(this.expand(list).path);
    seq.items.splice(index, 0, this.fresh(step));
  }
  /** New steps are written in the spread-out style, with short settings on one line. */
  private fresh(step: unknown): Node {
    if (typeof step === "string") return this.open.doc.createNode(step) as Node;
    const map = new YAMLMap();
    for (const [k, v] of Object.entries(step as Record<string, unknown>)) map.set(k, k === "do" ? this.open.doc.createNode(v) : this.value(v));
    return map;
  }
  remove(list: ListRef, index: number) {
    if (list.kind === "inline") {
      const map = this.map(list.path);
      map.items = map.items.filter((p) => list.foreign.includes(String(js(p.key))));
      return;
    }
    this.seq(list.path).items.splice(index, 1);
  }
  duplicate(list: ListRef, index: number) {
    const seq = this.seq(this.expand(list).path);
    const copy = (seq.items[index] as Node).clone() as Node;
    copy.commentBefore = undefined;
    seq.items.splice(index + 1, 0, copy);
  }
  move(from: ListRef, index: number, to: ListRef, at: number) {
    // Find both lists before changing anything: removing a step shifts the paths after it.
    const same = JSON.stringify(from) === JSON.stringify(to);
    const a = this.seq(this.expand(from).path);
    const b = same ? a : this.seq(this.expand(to).path);
    const [item] = a.items.splice(index, 1);
    b.items.splice(at, 0, item);
  }

  // ---- the script's own settings
  top(key: string): unknown {
    return js(this.open.doc.get(key, true));
  }
  setTop(key: string, value: unknown) {
    const root = this.map([]);
    if (value === undefined || value === null || value === "") root.delete(key);
    else if (root.has(key)) this.put(root, key, value);
    else {
      // Keep the usual order: name, ask, limit, steps.
      const order = ["name", "ask", "limit", "steps"];
      const after = order.slice(0, order.indexOf(key));
      let at = 0;
      root.items.forEach((p, i) => {
        if (after.includes(String(js(p.key)))) at = i + 1;
      });
      root.items.splice(at, 0, this.open.doc.createPair(key, value, { flow: typeof value !== "object" }) as never);
    }
  }
  /** One question under ask. */
  setEntry(section: "ask", name: string, value: unknown) {
    const root = this.map([]);
    if (!isMap(root.get(section, true))) this.setTop(section, {});
    const map = root.get(section, true) as unknown as YAMLMap;
    map.flow = false;
    if (value === undefined) map.delete(name);
    else if (isMap(map.get(name, true)) && typeof value === "object") {
      const old = map.get(name, true) as unknown as YAMLMap;
      const keep = value as Record<string, unknown>;
      for (const p of [...old.items]) if (!(String(js(p.key)) in keep)) old.delete(js(p.key));
      for (const [k, v] of Object.entries(keep)) this.put(old, k, v);
    } else this.put(map, name, value);
    if (!map.items.length) root.delete(section);
  }
  renameEntry(section: "ask", from: string, to: string) {
    const map = this.map([]).get(section, true);
    if (isMap(map)) {
      const p = map.items.find((p) => String(js(p.key)) === from);
      if (p) p.key = this.open.doc.createNode(to) as never;
    }
  }
}

// ---- values as people type them

/** "3" is a number, "true" is yes, everything else is text. */
export function asValue(text: string): unknown {
  const t = text.trim();
  if (/^[-+]?\d+(\.\d+)?$/.test(t)) return Number(t);
  if (t === "true" || t === "false") return t === "true";
  return text;
}

/** "1, 2, [a, b]" as a list. Null when it can't be read. */
export function asList(text: string): unknown[] | null {
  if (!text.trim()) return [];
  try {
    const v = parse(`[${text}]`);
    return Array.isArray(v) ? v : null;
  } catch {
    return null;
  }
}

/** The opposite of asList. */
export function listText(v: unknown): string {
  if (v === null || v === undefined) return "";
  if (!Array.isArray(v)) return String(v);
  return stringify(v, { collectionStyle: "flow", flowCollectionPadding: false, lineWidth: 0 }).trim().slice(1, -1);
}

/** A short line that says what a step does. */
export function summary(v: StepView): string {
  if (Array.isArray(v.main)) return listText(v.main);
  if (v.main && typeof v.main === "object") return Object.entries(v.main).map(([k, x]) => `${k} = ${x}`).join(", ");
  return v.main === null || v.main === undefined ? "" : String(v.main).split("\n")[0];
}

/** What a freshly added step looks like. */
export function newStep(name: string, words: Vocabulary): unknown {
  const spec = words.steps.find((s) => s.name === name)!;
  switch (name) {
    case "break":
      return "break";
    case "repeat":
      return { repeat: 3, do: [] };
    case "pick":
      return { pick: 1, from: words.areas.find((a) => a.shape.length === 1)?.name ?? "", best: [] };
    case "wait":
      return { wait: 1 };
    case "wait_still":
      return { wait_still: null };
    default:
      return { [name]: spec.main.kind === "images" ? [] : "" };
  }
}
