import { describe, expect, it } from "vitest";
import { stateOf, type Revision } from "../../src/drive/revisions";
import { deviceName, versionRows } from "../../src/drive/versionList";

function revision(
  id: string,
  base: string | null,
  at: number,
  dropped = false,
): Revision {
  return {
    id,
    name: "a.txt",
    type: "text/plain",
    size: 1,
    parts: [id],
    sha256: ["0".repeat(64)],
    base,
    at,
    modified: at,
    dropped,
    by: null,
  };
}

const [R1, R2, R3, R4] = ["r1", "r2", "r3", "r4"];

describe("version rows", () => {
  it("mark the current version and allow restoring the others", () => {
    const state = stateOf([
      revision(R1, null, 1),
      revision(R2, R1, 2),
      revision(R3, R2, 3),
    ]);
    const { kept } = versionRows(state, R3);

    expect(kept.map((row) => row.revision.id)).toEqual([R3, R2, R1]);
    expect(kept.map((row) => row.current)).toEqual([true, false, false]);
    expect(kept.map((row) => row.restorable)).toEqual([false, true, true]);
    expect(kept.map((row) => row.deletable)).toEqual([false, true, true]);
  });

  it("never offer to delete a chain that holds the listed revision", () => {
    const state = stateOf([
      revision(R1, null, 1),
      revision(R2, R1, 2),
      revision(R3, R2, 3),
    ]);
    const { kept } = versionRows(state, R1);

    expect(kept.map((row) => row.deletable)).toEqual([false, false, false]);
  });

  it("show both heads of a conflict and keep discarded ones apart", () => {
    const state = stateOf([
      revision(R1, null, 1),
      revision(R2, R1, 2),
      revision(R3, R1, 3),
      revision(R4, R1, 4, true),
    ]);
    const { kept, dropped } = versionRows(state, R3);

    expect(
      kept.filter((row) => row.head).map((row) => row.revision.id),
    ).toEqual([R3, R2]);
    expect(kept.find((row) => row.revision.id === R2)?.deletable).toBe(false);
    expect(dropped.map((row) => row.revision.id)).toEqual([R4]);
  });

  it("name devices by platform", () => {
    expect(deviceName("iphone")).toBe("iPhone");
    expect(deviceName(null)).toBeNull();
  });
});
