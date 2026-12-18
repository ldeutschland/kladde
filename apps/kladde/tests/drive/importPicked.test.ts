import { describe, expect, it, vi } from "vitest";
import type { Notebook } from "../../src/notebook/notebook";
import type { PickedFile } from "../../src/drive/nativePicking";

const calls = vi.hoisted(() => ({ discarded: [] as string[] }));

vi.mock("../../src/drive/drive", () => ({
  addFile: vi.fn(),
  createFolder: vi.fn(),
  addPicked: vi.fn(async (_: Notebook, picked: PickedFile) => {
    if (picked.name === "kaputt.txt") throw Error("File too large");
    await new Promise((done) => setTimeout(done, 1));

    return { id: picked.token };
  }),
}));

vi.mock("../../src/drive/nativePicking", () => ({
  discardPicked: vi.fn(async (tokens: string[]) => {
    calls.discarded.push(...tokens);
  }),
}));

const { importPicked } = await import("../../src/drive/importing");

function picked(name: string, index: number): PickedFile {
  return {
    token: `00000000-0000-4000-8000-00000000000${index}`,
    name,
    type: "text/plain",
    size: 1,
    modified: 0,
    folders: [],
  };
}

describe("importing picked files", () => {
  it("throws away the copies of every file that was not added", async () => {
    const files = ["a.txt", "kaputt.txt", "b.txt", "c.txt", "d.txt"].map(
      picked,
    );

    await expect(
      importPicked({} as Notebook, files, null, () => undefined),
    ).rejects.toThrow("File too large");

    expect(calls.discarded.sort()).toEqual(
      [files[1], files[3], files[4]].map((file) => file.token).sort(),
    );
  });
});
