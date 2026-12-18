import { describe, expect, it } from "vitest";
import type { DriveItem } from "../../src/drive/drive";
import {
  DEFAULT_VIEW,
  jumpTarget,
  parsedView,
  sortedItems,
} from "../../src/drive/driveLayout";
import {
  entryRows,
  rowOffsets,
  rowsInList,
  steppedIn,
  visibleSpan,
} from "../../src/drive/driveRows";
import { boxBetween, touching } from "../../src/drive/useMarquee";

function item(
  name: string,
  kind: DriveItem["kind"],
  size: number,
  modified: number,
): DriveItem {
  return {
    id: crypto.randomUUID(),
    kind,
    name,
    parent: null,
    size,
    type: "",
    modified,
    archived: null,
  };
}

const ITEMS = [
  item("b.pdf", "file", 300, 3),
  item("Zeta", "folder", 0, 1),
  item("a10.txt", "file", 10, 2),
  item("a9.zip", "file", 900, 4),
  item("Alpha", "folder", 0, 5),
];

function names(items: DriveItem[]) {
  return items.map((entry) => entry.name);
}

describe("drive layout", () => {
  it("reads only views it knows and falls back otherwise", () => {
    expect(
      parsedView(
        JSON.stringify({
          layout: "grid",
          sort: "size",
          descending: true,
          large: true,
        }),
      ),
    ).toEqual({
      layout: "grid",
      sort: "size",
      descending: true,
      large: true,
      group: "none",
      tree: true,
    });
    expect(
      parsedView(JSON.stringify({ group: "date", tree: false })),
    ).toMatchObject({ group: "date", tree: false });
    expect(parsedView(JSON.stringify({ group: "colour" }))).toMatchObject({
      group: "none",
    });
    expect(
      parsedView(JSON.stringify({ layout: "table", sort: "evil" })),
    ).toEqual(DEFAULT_VIEW);
    expect(parsedView("{oops")).toEqual(DEFAULT_VIEW);
    expect(parsedView(42)).toEqual(DEFAULT_VIEW);
    expect(parsedView("x".repeat(500))).toEqual(DEFAULT_VIEW);
    expect(parsedView("null")).toEqual(DEFAULT_VIEW);
  });

  it("keeps folders first and sorts the rest by the chosen key", () => {
    const sorted = (sort: (typeof DEFAULT_VIEW)["sort"], descending = false) =>
      names(sortedItems(ITEMS, { sort, descending }, "de"));

    expect(sorted("name")).toEqual([
      "Alpha",
      "Zeta",
      "a9.zip",
      "a10.txt",
      "b.pdf",
    ]);
    expect(sorted("name", true)).toEqual([
      "Zeta",
      "Alpha",
      "b.pdf",
      "a10.txt",
      "a9.zip",
    ]);
    expect(sorted("size", true)).toEqual([
      "Zeta",
      "Alpha",
      "a9.zip",
      "b.pdf",
      "a10.txt",
    ]);
    expect(sorted("modified")).toEqual([
      "Zeta",
      "Alpha",
      "a10.txt",
      "b.pdf",
      "a9.zip",
    ]);
    expect(sorted("kind")).toEqual([
      "Alpha",
      "Zeta",
      "b.pdf",
      "a10.txt",
      "a9.zip",
    ]);
  });

  it("steps through a list by rows and through a grid in two directions", () => {
    const list = entryRows([{ head: null, count: 5 }], 1);
    const grid = entryRows([{ head: null, count: 8 }], 3);
    const empty = entryRows([{ head: null, count: 0 }], 3);

    expect(steppedIn(list, -1, "ArrowDown", "list")).toBe(0);
    expect(steppedIn(list, 2, "ArrowDown", "list")).toBe(3);
    expect(steppedIn(list, 4, "ArrowDown", "list")).toBe(4);
    expect(steppedIn(list, 2, "ArrowLeft", "list")).toBeNull();
    expect(steppedIn(grid, 1, "ArrowDown", "grid")).toBe(4);
    expect(steppedIn(grid, 6, "ArrowDown", "grid")).toBe(6);
    expect(steppedIn(grid, 5, "ArrowDown", "grid")).toBe(7);
    expect(steppedIn(grid, 4, "ArrowUp", "grid")).toBe(1);
    expect(steppedIn(grid, 4, "ArrowLeft", "grid")).toBe(3);
    expect(steppedIn(grid, 0, "ArrowLeft", "grid")).toBe(0);
    expect(steppedIn(grid, 0, "Tab", "grid")).toBeNull();
    expect(steppedIn(empty, 0, "ArrowDown", "grid")).toBeNull();
  });

  it("steps over group heads into the same column of the next group", () => {
    const head = (key: string, count: number) => ({
      head: { key, label: key, count },
      count,
    });
    const rows = entryRows([head("a", 4), head("b", 5)], 3);

    expect(rows.map((row) => row.kind)).toEqual([
      "head",
      "items",
      "items",
      "head",
      "items",
      "items",
    ]);
    expect(steppedIn(rows, 1, "ArrowDown", "grid")).toBe(3);
    expect(steppedIn(rows, 3, "ArrowDown", "grid")).toBe(4);
    expect(steppedIn(rows, 2, "ArrowDown", "grid")).toBe(3);
    expect(steppedIn(rows, 6, "ArrowUp", "grid")).toBe(3);
    expect(steppedIn(rows, 3, "ArrowRight", "grid")).toBe(4);
  });

  it("draws only the rows in view plus a few around them", () => {
    const rows = entryRows([{ head: null, count: 1500 }], 1);
    const offsets = rowOffsets(rows, { item: 35, head: 0, gap: 0 });

    expect(visibleSpan(offsets, 0, 700)).toEqual({ first: 0, last: 29 });
    expect(visibleSpan(offsets, 35_000, 700)).toEqual({
      first: 992,
      last: 1029,
    });
    expect(visibleSpan(offsets, 60_000, 700)).toEqual({
      first: 1491,
      last: 1500,
    });
    expect(visibleSpan(offsets, -300, 700)).toEqual({ first: 0, last: 20 });
    expect(visibleSpan([0], 0, 700)).toEqual({ first: 0, last: 0 });
  });

  it("places rows of different heights where they are drawn", () => {
    const rows = entryRows(
      [
        { head: { key: "a", label: "A", count: 2 }, count: 2 },
        { head: { key: "b", label: "B", count: 1 }, count: 1 },
      ],
      2,
    );

    expect(rowOffsets(rows, { item: 100, head: 30, gap: 10 })).toEqual([
      0, 40, 150, 190, 300,
    ]);
  });

  it("keeps drawing rows when the shown range ends up past the list", () => {
    expect(rowsInList({ first: 10, last: 30 }, 100)).toEqual({
      first: 10,
      last: 30,
    });
    expect(rowsInList({ first: 992, last: 1028 }, 50)).toEqual({
      first: 42,
      last: 50,
    });
    expect(rowsInList({ first: 1500, last: 1500 }, 10)).toEqual({
      first: 2,
      last: 10,
    });
    expect(rowsInList({ first: 40, last: 80 }, 3)).toEqual({
      first: 0,
      last: 3,
    });
    expect(rowsInList({ first: 5, last: 5 }, 100)).toEqual({
      first: 5,
      last: 6,
    });
    expect(rowsInList({ first: 0, last: 0 }, 0)).toEqual({
      first: 0,
      last: 0,
    });
  });

  it("jumps to the first name that starts with what was typed", () => {
    const names = ["Archiv", "Bilder", "brief.txt", "Äpfel.txt"];

    expect(jumpTarget(names, "b", "de")).toBe(1);
    expect(jumpTarget(names, "BR", "de")).toBe(2);
    expect(jumpTarget(names, "ä", "de")).toBe(3);
    expect(jumpTarget(names, "z", "de")).toBe(-1);
    expect(jumpTarget(names, " ", "de")).toBe(-1);
  });

  it("selects what a drawn box touches", () => {
    const box = boxBetween({ x: 120, y: 90 }, { x: 10, y: 10 });

    expect(box).toEqual({ left: 10, top: 10, width: 110, height: 80 });
    expect(touching(box, { left: 100, top: 80, width: 50, height: 50 })).toBe(
      true,
    );
    expect(touching(box, { left: 121, top: 10, width: 50, height: 50 })).toBe(
      false,
    );
    expect(touching(box, { left: 0, top: 91, width: 500, height: 5 })).toBe(
      false,
    );
  });
});
