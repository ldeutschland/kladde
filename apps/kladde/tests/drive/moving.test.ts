import { describe, expect, it, vi } from "vitest";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : undefined,
  ),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, childPages, createFolder } =
  await import("../../src/drive/drive");
const { moveAll } = await import("../../src/drive/driveActions");
const { movedName } = await import("../../src/drive/copying");

describe("drive moves", () => {
  it("number a moved item whose name is already taken", () => {
    const taken = new Set(["brief.txt", "brief 2.txt", "fotos"]);

    expect(movedName("Brief.txt", taken, false)).toBe("Brief 3.txt");
    expect(movedName("Fotos", taken, true)).toBe("Fotos 2");
    expect(movedName("Neu.txt", taken, false)).toBe("Neu.txt");
  });

  it("keep both files when the target already holds the same name", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const target = createFolder(drive, "Ziel", null);

    await addFile(drive, new File(["alt"], "Brief.txt"), target.id);
    const moved = await addFile(drive, new File(["neu"], "brief.txt"), null);
    const other = await addFile(drive, new File(["x"], "Anderes.txt"), null);

    await moveAll(drive, [moved.id, other.id, target.id], target.id);

    const titles = childPages(drive, target.id)
      .map((page) => page.title)
      .sort();

    expect(titles).toEqual(["Anderes.txt", "Brief.txt", "brief 2.txt"]);
    expect(childPages(drive, null).map((page) => page.title)).toEqual(["Ziel"]);
  });

  it("leave items alone that went to the trash after they were copied", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const target = createFolder(drive, "Ziel", null);
    const file = await addFile(drive, new File(["x"], "Weg.txt"), null);

    await drive.trashBranch(file.id, Date.now());
    await moveAll(drive, [file.id], target.id);

    expect(drive.pages.get(file.id)?.parent).toBeNull();
  });
});
