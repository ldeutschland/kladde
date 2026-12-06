import { beforeEach, describe, expect, it, vi } from "vitest";

type Answer = unknown | ((args: Record<string, unknown>) => unknown);

const native = vi.hoisted(() => ({
  uploads: [] as string[],
  calls: [] as [string, Record<string, unknown>][],
  answers: new Map<string, Answer>(),
}));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    native.calls.push([name, args]);
    if (name === "load_state") return new ArrayBuffer(0);
    const answer = native.answers.get(name);

    return typeof answer === "function" ? answer(args) : answer;
  }),
  rawCommand: vi.fn(async (name: string) => {
    if (name !== "drive_add_part") throw Error("Unknown command");
    const id = crypto.randomUUID();

    native.uploads.push(id);

    return id;
  }),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, addVersion, TOO_MANY_VERSIONS } =
  await import("../../src/drive/drive");
const { fileState, hasRoom, partCount, MAX_KEPT_REVISIONS, MAX_REVISIONS } =
  await import("../../src/drive/revisions");
const { FILE_PART_BYTES } = await import("../../src/files/attachments");

function asked(name: string) {
  return native.calls.filter(([called]) => called === name);
}

beforeEach(() => {
  native.uploads.length = 0;
  native.calls.length = 0;
  native.answers.clear();
  native.answers.set("platform", "ios");
});

async function fileWith(content: string) {
  const drive = await Notebook.create("Drive", "drive");
  const entry = await addFile(drive, new File([content], "Bericht.txt"), null);

  return { drive, entry, first: fileState(entry).current! };
}

describe("new versions", () => {
  it("reuse a part this device holds with the same content", async () => {
    const { drive, entry, first } = await fileWith("gleich");

    native.answers.set("drive_reuse_part", () => true);
    native.uploads.length = 0;
    const second = await addVersion(drive, entry.id, new File(["gleich"], "x"));

    expect(second.parts).toEqual(first.parts);
    expect(second.base).toBe(first.id);
    expect(native.uploads).toHaveLength(0);
    expect(asked("drive_reuse_part")[0][1]).toMatchObject({
      space: drive.id,
      doc: entry.id,
      part: first.parts[0],
      sha256: first.sha256[0],
    });
  });

  it("upload the part when the device cannot vouch for it", async () => {
    const { drive, entry, first } = await fileWith("gleich");

    native.answers.set("drive_reuse_part", () => false);
    const second = await addVersion(drive, entry.id, new File(["gleich"], "x"));

    expect(second.parts[0]).not.toBe(first.parts[0]);
    expect(second.sha256).toEqual(first.sha256);
  });

  it("never ask about parts whose content changed", async () => {
    const { drive, entry } = await fileWith("eins");

    await addVersion(drive, entry.id, new File(["zwei"], "x"));

    expect(asked("drive_reuse_part")).toHaveLength(0);
  });

  it("keep the item name and note the device", async () => {
    const { drive, entry } = await fileWith("eins");
    const second = await addVersion(
      drive,
      entry.id,
      new File(["zwei"], "Anderer Name.txt"),
    );

    expect(second.name).toBe("Bericht.txt");
    expect(second.by).toBe("iphone");
    expect(entry.doc.getMap("files").get(second.id)).toMatchObject({
      by: "iphone",
    });
  });

  it("ask the device to make room with the new part count", async () => {
    const { drive, entry } = await fileWith("eins");

    await addVersion(drive, entry.id, new File(["zwei"], "x"));

    expect(asked("drive_prune_file")[0][1]).toEqual({
      space: drive.id,
      doc: entry.id,
      parts: 1,
    });
  });

  it("refuse a version the file has no room for", async () => {
    const { drive, entry } = await fileWith("eins");

    native.answers.set("drive_prune_file", false);

    await expect(
      addVersion(drive, entry.id, new File(["zwei"], "x")),
    ).rejects.toThrow(TOO_MANY_VERSIONS);
    expect(fileState(entry).revisions).toHaveLength(1);
  });
});

describe("room for versions", () => {
  it("count parts of at least one", () => {
    expect(partCount(0)).toBe(1);
    expect(partCount(FILE_PART_BYTES)).toBe(1);
    expect(partCount(FILE_PART_BYTES + 1)).toBe(2);
  });

  it("stop below the kept limits", async () => {
    const { entry } = await fileWith("eins");
    const state = fileState(entry);

    expect(hasRoom(state, 1)).toBe(true);
    expect(hasRoom(state, 8192)).toBe(false);
    expect(
      hasRoom(
        { ...state, revisions: Array(MAX_KEPT_REVISIONS).fill(state.current) },
        1,
      ),
    ).toBe(false);
  });

  it("keep the newest revisions when a document holds too many", async () => {
    const { entry, first } = await fileWith("eins");
    const files = entry.doc.getMap<Record<string, unknown>>("files");
    const listed = files.get(first.id)!;

    for (let n = 1; n <= MAX_REVISIONS; n++)
      files.set(crypto.randomUUID(), { ...listed, base: null, at: n });

    const kept = fileState(entry).revisions;

    expect(kept).toHaveLength(MAX_REVISIONS);
    expect(kept.some((revision) => revision.id === first.id)).toBe(true);
    expect(kept.some((revision) => revision.at === 1)).toBe(false);
  });
});
