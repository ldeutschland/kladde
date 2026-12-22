import { describe, expect, it } from "vitest";
import {
  askedFiles,
  checkedHeads,
  conflictsOf,
  listingFix,
  type HeadView,
} from "../../src/drive/headFixes";
import { driveItem } from "../../src/drive/drive";
import type { Page } from "../../src/notebook/notebook";

const DOC = "4b3a7f4e-7a4c-4f1e-9d2b-0c1d2e3f4a5b";
const OLD = "7c1d9e2f-3a4b-4c5d-8e6f-7a8b9c0d1e2f";
const NEW = "9e8d7c6b-5a49-4382-a716-151413121110";
const UPDATED = 1_700_000_000_000;

function page(revision?: string): Page {
  return {
    id: DOC,
    title: "Bericht.pdf",
    kind: "file",
    parent: null,
    order: 0,
    icon: "",
    favorite: false,
    archived: null,
    updated: UPDATED,
    cover: "",
    wide: false,
    size: 1,
    type: "application/pdf",
    modified: 1,
    revision,
  };
}

function view(known: boolean, at: number, heads = 1): HeadView {
  return {
    doc: DOC,
    current: { id: NEW, type: "application/pdf", size: 9, modified: 2, at },
    heads,
    known,
  };
}

describe("heads from the device", () => {
  it("accept well-formed views of asked files only", () => {
    const raw = [
      view(true, 5),
      { ...view(true, 5), doc: OLD },
      { ...view(true, 5), heads: 65 },
      { ...view(true, 5), known: "yes" },
      { ...view(true, 5), current: { ...view(true, 5).current, id: "x" } },
      { ...view(true, 5), current: { ...view(true, 5).current, type: "<b>" } },
      { ...view(true, 5), current: { ...view(true, 5).current, size: -1 } },
      { ...view(true, 5), current: null },
    ];

    const checked = checkedHeads(raw, new Set([DOC]));

    expect(checked).toHaveLength(2);
    expect(checked[1].current).toBeNull();
    expect(checkedHeads("nope", new Set([DOC]))).toEqual([]);
  });

  it("collect files with more than one head", () => {
    expect(
      conflictsOf([view(true, 5, 2), { ...view(true, 5), doc: OLD }]),
    ).toEqual(new Set([DOC]));
  });
});

describe("listing follows the winner", () => {
  it("fill in a listing that lost its first revision", () => {
    const lost = driveItem(page())!;

    expect(askedFiles([lost])).toEqual([{ doc: DOC, revision: DOC }]);
    expect(listingFix(page(), view(false, UPDATED - 1))?.revision).toBe(NEW);
  });

  it("wait for a file that has no revision yet", () => {
    const empty = { ...view(false, 1), current: null };

    expect(listingFix(page(), empty)).toBeNull();
  });

  it("move a superseded listing to the current revision", () => {
    expect(listingFix(page(OLD), view(true, 1))).toEqual({
      revision: NEW,
      size: 9,
      type: "application/pdf",
      modified: 2,
    });
  });

  it("leave a listing alone that already shows the winner", () => {
    expect(listingFix(page(NEW), view(true, 1))).toBeNull();
  });

  it("wait while the document lags behind a newer listing", () => {
    expect(listingFix(page(OLD), view(false, UPDATED - 1))).toBeNull();
  });

  it("drop a listing whose revision is gone and older than the winner", () => {
    expect(listingFix(page(OLD), view(false, UPDATED + 1))?.revision).toBe(NEW);
  });
});
