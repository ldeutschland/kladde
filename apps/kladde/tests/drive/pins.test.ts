import { describe, expect, it } from "vitest";
import { checkedPins, pinOf } from "../../src/drive/pins";
import type { Page } from "../../src/notebook/notebook";

const ROOT = "00000001-0000-4000-8000-000000000000";
const OUTER = "00000002-0000-4000-8000-000000000000";
const INNER = "00000003-0000-4000-8000-000000000000";
const FILE = "00000004-0000-4000-8000-000000000000";
const LOOSE = "00000005-0000-4000-8000-000000000000";

function page(id: string, parent: string | null): Page {
  return {
    id,
    title: id,
    kind: "folder",
    parent,
    order: 0,
    icon: "",
    favorite: false,
    archived: null,
    updated: 0,
    cover: "",
    wide: false,
  };
}

const pages = new Map(
  [
    page(OUTER, ROOT),
    page(INNER, OUTER),
    page(FILE, INNER),
    page(LOOSE, ROOT),
  ].map((entry) => [entry.id, entry]),
);

describe("offline pins", () => {
  it("tells direct pins from pins inherited through folders", () => {
    const pins = new Set([OUTER]);

    expect(pinOf(pages, pins, OUTER)).toBe("direct");
    expect(pinOf(pages, pins, FILE)).toBe("inherited");
    expect(pinOf(pages, pins, LOOSE)).toBeNull();
  });

  it("stops at a folder cycle", () => {
    const looped = new Map(pages);

    looped.set(OUTER, page(OUTER, INNER));

    expect(pinOf(looped, new Set([LOOSE]), FILE)).toBeNull();
  });

  it("keeps only identifiers from the native pin list", () => {
    expect(checkedPins([OUTER, "../etc", 4, null, FILE])).toEqual(
      new Set([OUTER, FILE]),
    );
    expect(checkedPins("nonsense")).toEqual(new Set());
  });
});
