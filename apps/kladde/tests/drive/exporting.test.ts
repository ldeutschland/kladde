import { describe, expect, it, vi } from "vitest";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : undefined,
  ),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, createFolder } = await import("../../src/drive/drive");
const { exportEntries } = await import("../../src/drive/exporting");

describe("drive folder export", () => {
  it("lists every file with its folders and keeps empty folders", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const trip = createFolder(drive, "Urlaub", null);
    const day = createFolder(drive, "Tag 1", trip.id);

    createFolder(drive, "Leer", trip.id);
    const plan = await addFile(drive, new File(["p"], "plan.txt"), day.id);
    const note = await addFile(drive, new File(["n"], "notiz.txt"), trip.id);
    const gone = await addFile(drive, new File(["g"], "weg.txt"), trip.id);

    await drive.trashBranch(gone.id, Date.now());
    const entries = exportEntries(drive, trip.id);
    const shown = entries
      .map(({ folders, file }) => [...folders, file?.name ?? "/"].join("/"))
      .sort();

    expect(shown).toEqual(["Leer//", "Tag 1/plan.txt", "notiz.txt"]);
    expect(
      entries.find((entry) => entry.file?.name === "plan.txt")?.file,
    ).toEqual({
      name: "plan.txt",
      doc: plan.id,
      revision: drive.pages.get(plan.id)?.revision,
    });
    expect(entries.some((entry) => entry.file?.doc === note.id)).toBe(true);
  });

  it("refuses folder trees that are too deep", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const top = createFolder(drive, "0", null);
    let parent = top.id;

    for (let depth = 1; depth <= 40; depth++)
      parent = createFolder(drive, String(depth), parent).id;

    expect(() => exportEntries(drive, top.id)).toThrow("Too many files");
  });
});
