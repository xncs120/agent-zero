import { describe, expect, it } from "vitest";
import { contains, cornerAt, dragCorner, fit, growRect, keepVisible, moveRect, pinch, rectBetween, toImage, toStage, zoomAt } from "./geometry";

const img = { w: 1920, h: 1080 };

describe("view", () => {
  it("fits and centres the image", () => {
    const v = fit(img, { w: 976, h: 1000 });
    expect(v.s).toBeCloseTo(0.5);
    expect(v.tx).toBeCloseTo(8);
    expect(v.ty).toBeCloseTo((1000 - 540) / 2);
  });
  it("converts there and back", () => {
    const v = { s: 0.37, tx: 12, ty: -40 };
    const r = toStage(v, { x: 100, y: 200, w: 30, h: 40 });
    const p = toImage(v, r);
    expect(p.x).toBeCloseTo(100);
    expect(p.y).toBeCloseTo(200);
  });
  it("zooms around the pointer and respects the limits", () => {
    const v = { s: 1, tx: 10, ty: 20 };
    const at = { x: 300, y: 200 };
    const z = zoomAt(v, at, 2, 0.1, 8);
    expect(toImage(z, at)).toEqual(toImage(v, at));
    expect(z.s).toBe(2);
    expect(zoomAt(v, at, 100, 0.1, 8).s).toBe(8);
    expect(zoomAt(v, at, 0.001, 0.1, 8).s).toBe(0.1);
  });
  it("pinching keeps the same image points under the fingers", () => {
    const v = { s: 0.5, tx: 0, ty: 0 };
    const from: [{ x: number; y: number }, { x: number; y: number }] = [{ x: 100, y: 100 }, { x: 200, y: 100 }];
    const to: typeof from = [{ x: 60, y: 150 }, { x: 260, y: 150 }];
    const z = pinch(v, from, to, 0.1, 8);
    for (const i of [0, 1]) {
      const before = toImage(v, from[i]);
      const after = toImage(z, to[i]);
      expect(after.x).toBeCloseTo(before.x);
      expect(after.y).toBeCloseTo(before.y);
    }
  });
  it("keeps part of the image on the stage", () => {
    const v = keepVisible({ s: 1, tx: -99999, ty: 99999 }, img, { w: 800, h: 600 });
    expect(v.tx + img.w).toBe(48);
    expect(v.ty).toBe(600 - 48);
  });
});

describe("box", () => {
  it("works in every drag direction and stays inside", () => {
    const want = { x: 10, y: 20, w: 30, h: 40 };
    expect(rectBetween({ x: 10, y: 20 }, { x: 40, y: 60 }, img)).toEqual(want);
    expect(rectBetween({ x: 40, y: 60 }, { x: 10, y: 20 }, img)).toEqual(want);
    expect(rectBetween({ x: -50, y: -50 }, { x: 9999, y: 9999 }, img)).toEqual({ x: 0, y: 0, w: 1920, h: 1080 });
  });
  it("covers partly selected pixels and is never empty", () => {
    expect(rectBetween({ x: 10.6, y: 20.2 }, { x: 12.1, y: 20.3 }, img)).toEqual({ x: 10, y: 20, w: 3, h: 1 });
    expect(rectBetween({ x: 5, y: 5 }, { x: 5, y: 5 }, img)).toEqual({ x: 5, y: 5, w: 1, h: 1 });
    expect(rectBetween({ x: 5000, y: 5000 }, { x: 5001, y: 5001 }, img)).toEqual({ x: 1919, y: 1079, w: 1, h: 1 });
  });
  it("moves and grows without leaving the image", () => {
    const r = { x: 10, y: 10, w: 100, h: 50 };
    expect(moveRect(r, -50, 5, img)).toEqual({ x: 0, y: 15, w: 100, h: 50 });
    expect(moveRect(r, 5000, 5000, img)).toEqual({ x: 1820, y: 1030, w: 100, h: 50 });
    expect(growRect(r, -500, 3, img)).toEqual({ x: 10, y: 10, w: 1, h: 53 });
    expect(growRect(r, 5000, 0, img).w).toBe(1910);
  });
  it("drags one corner and flips when pulled past the other", () => {
    const r = { x: 100, y: 100, w: 50, h: 50 };
    expect(dragCorner(r, "se", { x: 180, y: 190 }, img)).toEqual({ x: 100, y: 100, w: 80, h: 90 });
    expect(dragCorner(r, "nw", { x: 90, y: 95 }, img)).toEqual({ x: 90, y: 95, w: 60, h: 55 });
    expect(dragCorner(r, "ne", { x: 160, y: 90 }, img)).toEqual({ x: 100, y: 90, w: 60, h: 60 });
    expect(dragCorner(r, "se", { x: 60, y: 60 }, img)).toEqual({ x: 60, y: 60, w: 40, h: 40 });
  });
  it("finds the nearest corner within reach", () => {
    const v = { s: 2, tx: 10, ty: 0 };
    const r = { x: 0, y: 0, w: 20, h: 20 };
    expect(cornerAt(v, r, { x: 12, y: 3 }, 10)).toBe("nw");
    expect(cornerAt(v, r, { x: 48, y: 42 }, 10)).toBe("se");
    expect(cornerAt(v, r, { x: 30, y: 20 }, 10)).toBeNull();
    expect(contains(r, { x: 19.9, y: 0 })).toBe(true);
    expect(contains(r, { x: 20, y: 0 })).toBe(false);
  });
});
