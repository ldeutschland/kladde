import { describe, expect, it } from "vitest";
import {
  checkedPlace,
  checkedRouting,
  placeTakes,
} from "../../src/capture/shareRouting";

const SPACE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const PAGE = "1b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d";
const BATCH = "5a2f0c1e-8d3b-4f6a-9c7e-1b2d3e4f5a6b";

function routing(changes: Record<string, unknown> = {}) {
  return {
    content: "text",
    batch: BATCH,
    index: 0,
    title: "Einkauf",
    place: { kind: "page", space: SPACE, id: PAGE },
    ...changes,
  };
}

describe("share places", () => {
  it("keep only known shapes with plain IDs", () => {
    expect(checkedPlace({ kind: "quickNotes" })).toEqual({
      kind: "quickNotes",
      space: null,
    });
    expect(checkedPlace({ kind: "webClips", space: SPACE })).toEqual({
      kind: "webClips",
      space: SPACE,
    });
    expect(checkedPlace({ kind: "notebook", space: SPACE })).toEqual({
      kind: "notebook",
      space: SPACE,
    });
    expect(checkedPlace({ kind: "folder", space: SPACE, id: PAGE })).toEqual({
      kind: "folder",
      space: SPACE,
      id: PAGE,
    });
    expect(checkedPlace({ kind: "driveInbox" })).toEqual({
      kind: "driveInbox",
    });
    expect(checkedPlace({ kind: "page", space: SPACE })).toBeNull();
    expect(checkedPlace({ kind: "notebook" })).toBeNull();
    expect(checkedPlace({ kind: "quickNotes", space: "../x" })).toBeNull();
    expect(checkedPlace({ kind: "page", space: SPACE, id: "PAGE" })).toBeNull();
    expect(checkedPlace({ kind: "elsewhere", space: SPACE })).toBeNull();
    expect(checkedPlace(null)).toBeNull();
    expect(checkedPlace([])).toBeNull();
  });

  it("take only content that fits them", () => {
    expect(placeTakes({ kind: "driveInbox" }, "file")).toBe(true);
    expect(placeTakes({ kind: "driveInbox" }, "text")).toBe(false);
    expect(placeTakes({ kind: "webClips", space: null }, "clip")).toBe(true);
    expect(placeTakes({ kind: "webClips", space: null }, "file")).toBe(false);
    expect(placeTakes({ kind: "notebook", space: SPACE }, "file")).toBe(true);
  });
});

describe("share routing", () => {
  it("accepts a well-formed routing", () => {
    expect(checkedRouting(routing())).toEqual(routing());
  });

  it("refuses broken parts", () => {
    expect(checkedRouting(routing({ content: "video" }))).toBeNull();
    expect(checkedRouting(routing({ batch: "batch" }))).toBeNull();
    expect(checkedRouting(routing({ index: -1 }))).toBeNull();
    expect(checkedRouting(routing({ index: 1.5 }))).toBeNull();
    expect(checkedRouting(routing({ index: 256 }))).toBeNull();
    expect(checkedRouting(routing({ title: "a\u0007b" }))).toBeNull();
    expect(checkedRouting(routing({ title: "x".repeat(201) }))).toBeNull();
    expect(checkedRouting(routing({ title: 7 }))).toBeNull();
    expect(
      checkedRouting(routing({ place: { kind: "driveInbox" } })),
    ).toBeNull();
    expect(checkedRouting("routing")).toBeNull();
  });

  it("counts title length in characters, not UTF-16 units", () => {
    expect(checkedRouting(routing({ title: "😀".repeat(200) }))).not.toBeNull();
  });
});
