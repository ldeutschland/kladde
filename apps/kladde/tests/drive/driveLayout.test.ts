import { describe, expect, it } from "vitest";
import type { DriveItem } from "../../src/drive/drive";
import {
  DEFAULT_VIEW,
  jumpTarget,
  parsedView,
  rowsInList,
  sortedItems,
  stepped,
  visibleRows,
} from "../../src/drive/driveLayout";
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
    ).toEqual({ layout: "grid", sort: "size", descending: true, large: true });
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
    expect(stepped(-1, "ArrowDown", "list", 1, 5)).toBe(0);
    expect(stepped(2, "ArrowDown", "list", 1, 5)).toBe(3);
    expect(stepped(4, "ArrowDown", "list", 1, 5)).toBe(4);
    expect(stepped(2, "ArrowLeft", "list", 1, 5)).toBeNull();
    expect(stepped(1, "ArrowDown", "grid", 3, 8)).toBe(4);
    expect(stepped(6, "ArrowDown", "grid", 3, 8)).toBe(6);
    expect(stepped(4, "ArrowUp", "grid", 3, 8)).toBe(1);
    expect(stepped(4, "ArrowLeft", "grid", 3, 8)).toBe(3);
    expect(stepped(0, "ArrowLeft", "grid", 3, 8)).toBe(0);
    expect(stepped(0, "Tab", "grid", 3, 8)).toBeNull();
    expect(stepped(0, "ArrowDown", "grid", 3, 0)).toBeNull();
  });

  it("draws only the rows in view plus a few around them", () => {
    expect(visibleRows(0, 700, 35, 1500)).toEqual({ first: 0, last: 28 });
    expect(visibleRows(35_000, 700, 35, 1500)).toEqual({
      first: 992,
      last: 1028,
    });
    expect(visibleRows(60_000, 700, 35, 1500)).toEqual({
      first: 1500,
      last: 1500,
    });
    expect(visibleRows(-300, 700, 35, 1500)).toEqual({ first: 0, last: 20 });
    expect(visibleRows(0, 700, 0, 12)).toEqual({ first: 0, last: 12 });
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
