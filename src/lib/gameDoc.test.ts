import { describe, expect, it } from "vitest";
import { areaPlace, asName, editGame, imageLooks, nameProblem, nearPlace, newGame, placeText, places, pointPlace, removePlace, setImageArea, setPlace } from "./gameDoc";

const pc = { exe: "StarRail.exe", title: null, click: "normal" };

describe("games", () => {
  it("writes a new game", () => {
    expect(newGame("Star Rail: one", { pc, phone: null })).toBe('format: 1\nname: "Star Rail: one"\nrun_on:\n  pc: { exe: StarRail.exe }\n');
    expect(newGame("X", { pc: { ...pc, title: "Rail", click: "background" }, phone: { app: "com.x" } })).toBe("format: 1\nname: X\nrun_on:\n  pc: { exe: StarRail.exe, title: Rail, click: background }\n  phone: { app: com.x }\n");
    expect(newGame("X", { pc: null, phone: null })).toBe("format: 1\nname: X\n");
  });
  it("edits without losing anything else", () => {
    const t = "# mine\nformat: 1\nname: Old # here\npace: 0.5\nrun_on:\n  pc: { exe: a.exe }\npoints:\n  # the big one\n  a: [1, 2]\n";
    const u = editGame(t, "New", { pc: null, phone: { app: "com.y" } });
    expect(u).toContain("# mine");
    expect(u).toContain("name: New");
    expect(u).toContain("phone: { app: com.y }");
    expect(u).not.toContain("a.exe");
    expect(u).toContain("# the big one");
    expect(u).toContain("pace: 0.5");
    expect(() => editGame("a: [", "x", { pc, phone: null })).toThrow();
  });
});

describe("points, areas and images", () => {
  it("adds, lists and removes them", () => {
    let t = newGame("X", { pc, phone: null });
    t = setPlace(t, "points", "next", { right: 10, bottom: 20 }, false);
    expect(t).toContain("points:\n  next: { right: 10, bottom: 20 }\n");
    t = setPlace(t, "areas", "card", { left: 1, top: 2, width: 3, height: 4 }, true);
    t = setPlace(t, "areas", "card", { left: 5, top: 2, width: 3, height: 4 }, true);
    t = setPlace(t, "areas", "card", { left: 9, top: 2, width: 3, height: 4 }, true);
    expect(t).toContain("  card:\n    - { left: 1, top: 2, width: 3, height: 4 }\n    - { left: 5, top: 2, width: 3, height: 4 }\n    - { left: 9, top: 2, width: 3, height: 4 }\n");
    expect(places(t, "areas")).toEqual([{ name: "card", count: 3, place: null }]);
    expect(places(t, "points")).toEqual([{ name: "next", count: 0, place: { right: 10, bottom: 20 } }]);
    t = setPlace(t, "areas", "card", { left: 0, top: 0, width: 1, height: 1 }, false);
    expect(places(t, "areas")).toEqual([{ name: "card", count: 0, place: { left: 0, top: 0, width: 1, height: 1 } }]);
    expect(removePlace(t, "areas", "card")).not.toContain("areas");
    // A point written as [x, y] is one point, not a list of two.
    t = "points:\n  a: [1, 2]\n";
    expect(places(t, "points")).toEqual([{ name: "a", count: 0, place: { left: 1, top: 2 } }]);
    expect(places(setPlace(t, "points", "a", { left: 3, top: 4 }, true), "points")).toEqual([{ name: "a", count: 2, place: null }]);
    expect(places("areas:\n  b: [5, 6, 7, 8]\n  c: { left: 1 }\n  d: [[1, 2]]\n", "areas").map((p) => p.place)).toEqual([{ left: 5, top: 6, width: 7, height: 8 }, { left: 1 }, null]);
  });
  it("says where places are", () => {
    expect(placeText({ right: 10, bottom: 20 })).toBe("right 10, bottom 20");
    expect(placeText({ center: -5, top: 0, width: 200, height: 80 })).toBe("center -5, top 0, 200 × 80");
  });
  it("remembers where images are", () => {
    let t = setImageArea("format: 1\n", "start", { left: 1, top: 2, width: 3, height: 4 });
    expect(t).toBe("format: 1\nimages:\n  start: { in: { left: 1, top: 2, width: 3, height: 4 } }\n");
    t = setImageArea(t.replace("in:", "score: 0.9, in:"), "start", null);
    expect(t).toBe("format: 1\nimages:\n  start: { score: 0.9 }\n");
    expect(setImageArea("format: 1\n", "x", null)).toBe("format: 1\n");
    expect(setImageArea("format: 1\nimages:\n  x: { in: [1, 2, 3, 4] }\n", "x", null)).toBe("format: 1\n");
    // In an area, by its name.
    t = setImageArea("format: 1\nimages:\n  start: { in: [1, 2, 3, 4], score: 0.9 }\n", "start", "bar");
    expect(t).toBe("format: 1\nimages:\n  start: { in: bar, score: 0.9 }\n");
    expect(imageLooks(t + "  end: { in: { left: 1, top: 2, width: 3, height: 4 } }\n  plain: { score: 0.8 }\n")).toEqual({ start: "bar", end: { left: 1, top: 2, width: 3, height: 4 } });
  });
  it("measures from the nearest edge", () => {
    expect(pointPlace(100, 700, 1280, 720)).toEqual({ left: 100, bottom: 20 });
    expect(pointPlace(640, 360, 1280, 720)).toEqual({ center: 0, middle: 0 });
    expect(pointPlace(1200, 10, 1280, 720)).toEqual({ right: 80, top: 10 });
    expect(areaPlace({ x: 1100, y: 600, w: 100, h: 50 }, 1280, 720)).toEqual({ right: 80, bottom: 70, width: 100, height: 50 });
    expect(nearPlace({ x: 10, y: 600, w: 100, h: 100 }, 1280, 720)).toEqual({ left: 0, bottom: 0, width: 158, height: 168 });
  });
  it("makes usable names", () => {
    expect(["Start Quest!", "AP 回復", "1st", "__x__", "é"].map(asName)).toEqual(["start_quest", "ap", "_1st", "x", ""]);
    expect([nameProblem("start_1"), nameProblem("")]).toEqual(["", ""]);
    expect(nameProblem("Start")).not.toBe("");
    expect(nameProblem("a-b")).not.toBe("");
  });
});
