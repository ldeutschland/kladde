import { describe, expect, it } from "vitest";
import type { DriveItem } from "../../src/drive/drive";
import {
  DEFAULT_VIEW,
  parsedView,
  sortedItems,
  stepped,
} from "../../src/drive/driveLayout";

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
});
