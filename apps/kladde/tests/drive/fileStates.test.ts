import { describe, expect, it } from "vitest";
import { checkedStates, withTransfers } from "../../src/drive/fileStates";

const SPACE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const A = "11111111-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const B = "22222222-2b7a-4c1e-9b1a-0f6f3c2d1a00";

describe("drive file states", () => {
  it("keep only known states for files that were asked about", () => {
    const states = checkedStates(
      [
        [A, "synced"],
        [B, "exploded"],
        ["33333333-2b7a-4c1e-9b1a-0f6f3c2d1a00", "cloud"],
        [A],
        "nonsense",
      ],
      new Set([A, B]),
    );

    expect([...states]).toEqual([[A, "synced"]]);
    expect(checkedStates({ A: "synced" }, new Set([A])).size).toBe(0);
  });

  it("show running transfers of this drive over the stored state", () => {
    const merged = withTransfers(
      new Map([
        [A, "waiting"],
        [B, "cloud"],
      ]),
      [
        { space: SPACE, doc: A, direction: "up", done: 1, total: 2 },
        { space: SPACE, doc: B, direction: "down", done: 1, total: 2 },
        { space: A, doc: B, direction: "up", done: 1, total: 2 },
      ],
      SPACE,
    );

    expect(merged.get(A)).toBe("uploading");
    expect(merged.get(B)).toBe("downloading");
  });
});
