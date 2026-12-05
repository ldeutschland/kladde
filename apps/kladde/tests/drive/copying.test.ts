import { describe, expect, it, vi } from "vitest";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) => {
    if (name === "load_state") return new ArrayBuffer(0);
    if (name === "drive_copy_part") return crypto.randomUUID();

    return undefined;
  }),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, childPages, createFolder } =
  await import("../../src/drive/drive");
const { copyItems, copyName } = await import("../../src/drive/copying");
const { fileState } = await import("../../src/drive/revisions");

type Drive = InstanceType<typeof Notebook>;

function titles(drive: Drive, parent: string | null) {
  return childPages(drive, parent)
    .map((page) => page.title)
    .sort();
}

function named(drive: Drive, parent: string | null, title: string) {
  return childPages(drive, parent).find((page) => page.title === title)!;
}

describe("drive copies", () => {
  it("name a copy after the original without clashing", () => {
    const taken = new Set(["notiz.txt", "notiz kopie.txt", "v1.2", ".env"]);

    expect(copyName("Bild.png", taken, "Kopie", false)).toBe("Bild.png");
    expect(copyName("Notiz.txt", taken, "Kopie", false)).toBe(
      "Notiz Kopie 2.txt",
    );
    expect(copyName("NOTIZ.TXT", new Set(["notiz.txt"]), "Kopie", false)).toBe(
      "NOTIZ Kopie.TXT",
    );
    expect(copyName("v1.2", taken, "Kopie", true)).toBe("v1.2 Kopie");
    expect(copyName(".env", taken, "Kopie", false)).toBe(".env Kopie");
  });

  it("copy a folder with its files into new parts of the same content", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const holiday = createFolder(drive, "Urlaub", null);
    const beach = createFolder(drive, "Strand", holiday.id);
    const original = await addFile(drive, new File(["abc"], "a.txt"), beach.id);

    await copyItems(drive, [holiday.id], null, "Kopie");

    const copy = named(drive, null, "Urlaub Kopie");
    const copiedBeach = named(drive, copy.id, "Strand");
    const copiedFile = named(drive, copiedBeach.id, "a.txt");
    const before = fileState(original).current!;
    const after = fileState(await drive.load(copiedFile.id)).current!;

    expect(titles(drive, null)).toEqual(["Urlaub", "Urlaub Kopie"]);
    expect(after.sha256).toEqual(before.sha256);
    expect(after.size).toBe(before.size);
    expect(after.base).toBeNull();
    expect(after.parts).toHaveLength(before.parts.length);
    expect(after.parts).not.toEqual(before.parts);
    expect(copiedFile.revision).toBe(after.id);
  });

  it("never copy a folder into itself or below itself", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const outer = createFolder(drive, "Außen", null);
    const inner = createFolder(drive, "Innen", outer.id);

    await copyItems(drive, [outer.id], outer.id, "Kopie");
    await copyItems(drive, [outer.id], inner.id, "Kopie");

    expect(titles(drive, outer.id)).toEqual(["Innen"]);
    expect(titles(drive, inner.id)).toEqual([]);
  });

  it("refuse folder trees deeper than an import may be, before copying any", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const top = createFolder(drive, "0", null);
    let parent = top.id;

    for (let depth = 1; depth <= 40; depth++)
      parent = createFolder(drive, String(depth), parent).id;

    await expect(copyItems(drive, [top.id], null, "Kopie")).rejects.toThrow(
      "Too many files",
    );
    expect(titles(drive, null)).toEqual(["0"]);
  });
});
