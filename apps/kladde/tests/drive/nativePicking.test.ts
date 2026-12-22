import { describe, expect, it } from "vitest";
import {
  checkedPicked,
  checkedPicks,
  checkedSaved,
} from "../../src/drive/nativePicking";

const TOKEN = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const PART = "00000001-6f1d-4c3e-8b7a-4c1e9b1a0f6f";
const HASH = "ab".repeat(32);

function picked(changes: Record<string, unknown> = {}) {
  return {
    token: TOKEN,
    name: "Plan.txt",
    type: "text/plain",
    size: 4,
    modified: 1_760_000_000_000,
    folders: ["Reise", "Tag 1"],
    ...changes,
  };
}

describe("native picking", () => {
  it("keeps only well-formed picked files", () => {
    const found = checkedPicked([
      picked(),
      picked({ token: "../etc" }),
      picked({ name: "" }),
      picked({ name: "x".repeat(300) }),
      picked({ size: -1 }),
      picked({ folders: "Reise" }),
      picked({ folders: Array(40).fill("a") }),
      null,
    ]);

    expect(found).toEqual([picked()]);
    expect(checkedPicked("nonsense")).toEqual([]);
    expect(checkedPicks("nonsense")).toEqual({ files: [], missed: 0 });
    expect(checkedPicks({ files: [], missed: 2 }).missed).toBe(2);
    expect(checkedPicks({ files: [], missed: -1 }).missed).toBe(0);
  });

  it("accepts stored parts only with matching hashes", () => {
    expect(checkedSaved({ parts: [PART], sha256: [HASH], size: 4 })).toEqual({
      parts: [PART],
      sha256: [HASH],
      size: 4,
    });
    expect(checkedSaved({ parts: [PART], sha256: [], size: 4 })).toBeNull();
    expect(checkedSaved({ parts: [], sha256: [], size: 0 })).toBeNull();
    expect(
      checkedSaved({ parts: ["../x"], sha256: [HASH], size: 4 }),
    ).toBeNull();
    expect(checkedSaved({ parts: [PART], sha256: ["zz"], size: 4 })).toBeNull();
    expect(
      checkedSaved({ parts: [PART], sha256: [HASH], size: -4 }),
    ).toBeNull();
  });
});
