export interface Point {
  x: number;
  y: number;
}
export interface Size {
  w: number;
  h: number;
}
export interface Rect extends Point, Size {}

/** Maps image pixels to the stage: stage = image * s + t. */
export interface View {
  s: number;
  tx: number;
  ty: number;
}
export type Corner = "nw" | "ne" | "sw" | "se";

const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

/** Shows the whole image, centred. */
export function fit(img: Size, stage: Size, pad = 8): View {
  const s = Math.max(Math.min((stage.w - pad * 2) / img.w, (stage.h - pad * 2) / img.h), 0.01);
  return { s, tx: (stage.w - img.w * s) / 2, ty: (stage.h - img.h * s) / 2 };
}

export function toImage(v: View, p: Point): Point {
  return { x: (p.x - v.tx) / v.s, y: (p.y - v.ty) / v.s };
}

export function toStage(v: View, r: Rect): Rect {
  return { x: r.x * v.s + v.tx, y: r.y * v.s + v.ty, w: r.w * v.s, h: r.h * v.s };
}

/** Zooms while the image point under `at` stays where it is. */
export function zoomAt(v: View, at: Point, factor: number, min: number, max: number): View {
  const s = clamp(v.s * factor, min, max);
  const p = toImage(v, at);
  return { s, tx: at.x - p.x * s, ty: at.y - p.y * s };
}

/** Two fingers: the image points under them follow the fingers. */
export function pinch(v: View, from: [Point, Point], to: [Point, Point], min: number, max: number): View {
  const gap = (p: [Point, Point]) => Math.hypot(p[0].x - p[1].x, p[0].y - p[1].y);
  const mid = (p: [Point, Point]) => ({ x: (p[0].x + p[1].x) / 2, y: (p[0].y + p[1].y) / 2 });
  const [a, b] = [mid(from), mid(to)];
  const z = zoomAt(v, a, gap(to) / Math.max(gap(from), 1), min, max);
  return { s: z.s, tx: z.tx + b.x - a.x, ty: z.ty + b.y - a.y };
}

/** Never lets the image be dragged completely out of sight. */
export function keepVisible(v: View, img: Size, stage: Size, margin = 48): View {
  return {
    s: v.s,
    tx: clamp(v.tx, margin - img.w * v.s, stage.w - margin),
    ty: clamp(v.ty, margin - img.h * v.s, stage.h - margin),
  };
}

/** The box between two points: whole pixels, inside the image, at least one pixel. */
export function rectBetween(a: Point, b: Point, img: Size): Rect {
  const side = (p: number, q: number, max: number): [number, number] => {
    const lo = clamp(Math.floor(Math.min(p, q)), 0, max - 1);
    const hi = clamp(Math.ceil(Math.max(p, q)), lo + 1, max);
    return [lo, hi - lo];
  };
  const [x, w] = side(a.x, b.x, img.w);
  const [y, h] = side(a.y, b.y, img.h);
  return { x, y, w, h };
}

export function moveRect(r: Rect, dx: number, dy: number, img: Size): Rect {
  return { ...r, x: clamp(Math.round(r.x + dx), 0, img.w - r.w), y: clamp(Math.round(r.y + dy), 0, img.h - r.h) };
}

/** Grows or shrinks the right and bottom edges. */
export function growRect(r: Rect, dw: number, dh: number, img: Size): Rect {
  return { ...r, w: clamp(r.w + dw, 1, img.w - r.x), h: clamp(r.h + dh, 1, img.h - r.y) };
}

/** Moves one corner; the opposite corner stays. */
export function dragCorner(r: Rect, c: Corner, p: Point, img: Size): Rect {
  const fixed = { x: c.endsWith("w") ? r.x + r.w : r.x, y: c.startsWith("n") ? r.y + r.h : r.y };
  return rectBetween(fixed, { x: Math.round(p.x), y: Math.round(p.y) }, img);
}

/** The corner near a stage point, if any. */
export function cornerAt(v: View, r: Rect, p: Point, reach: number): Corner | null {
  const b = toStage(v, r);
  const spots: [Corner, number, number][] = [
    ["nw", b.x, b.y],
    ["ne", b.x + b.w, b.y],
    ["sw", b.x, b.y + b.h],
    ["se", b.x + b.w, b.y + b.h],
  ];
  let best: Corner | null = null;
  let near = reach;
  for (const [c, x, y] of spots) {
    const d = Math.hypot(p.x - x, p.y - y);
    if (d <= near) [best, near] = [c, d];
  }
  return best;
}

export function contains(r: Rect, p: Point): boolean {
  return p.x >= r.x && p.y >= r.y && p.x < r.x + r.w && p.y < r.y + r.h;
}
