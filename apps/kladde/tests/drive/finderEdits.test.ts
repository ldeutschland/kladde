import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FinderChange } from "../../src/drive/finderRequests";

const native = vi.hoisted(() => ({ bases: [] as unknown[] }));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    if (name === "load_state") return new ArrayBuffer(0);
    if (name === "platform") return "macos";
    if (name === "drive_file_states") return [];
    if (name !== "drive_import") return undefined;
    native.bases.push(args.base);

    return {
      parts: [crypto.randomUUID()],
      sha256: ["ab".repeat(32)],
      size: 5,
    };
  }),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, addVersion } = await import("../../src/drive/drive");
const { fileState } = await import("../../src/drive/revisions");
const { applyFinderChange, checkedRequest } =
  await import("../../src/drive/finderRequests");

const TRASHED = 5;

async function driveWithFile() {
  const drive = await Notebook.create("Drive", "drive");
  const entry = await addFile(drive, new File(["eins"], "Brief.txt"), null);

  return { drive, entry, first: fileState(entry).current!.id };
}

function edit(id: string, base: string | null) {
  return {
    action: "update",
    id,
    name: null,
    moved: false,
    parent: null,
    picked: {
      token: crypto.randomUUID(),
      name: "Brief.txt",
      type: "text/plain",
      size: 5,
      modified: 5,
      folders: [],
    },
    base,
  } as unknown as FinderChange;
}

beforeEach(() => {
  native.bases.length = 0;
});

describe("files saved in the Finder", () => {
  it("shows a conflict with a version that the Finder had not seen", async () => {
    const { drive, entry, first } = await driveWithFile();
    const remote = await addVersion(
      drive,
      entry.id,
      new File(["zwei"], "Brief.txt"),
    );

    await applyFinderChange(drive, edit(entry.id, first));

    expect(fileState(entry).conflict).toBe(true);
    expect(fileState(entry).heads).toContain(remote.id);
    expect(native.bases).toEqual([first]);
  });

  it("builds on the current version when the base is current, unknown or missing", async () => {
    const { drive, entry, first } = await driveWithFile();

    await applyFinderChange(drive, edit(entry.id, first));
    await applyFinderChange(drive, edit(entry.id, crypto.randomUUID()));
    await applyFinderChange(drive, edit(entry.id, null));

    expect(fileState(entry).conflict).toBe(false);
    expect(fileState(entry).revisions).toHaveLength(4);
  });

  it("brings a trashed file back with the edit", async () => {
    const { drive, entry, first } = await driveWithFile();

    await drive.trashBranch(entry.id, TRASHED);
    await applyFinderChange(drive, edit(entry.id, first));

    expect(drive.pages.get(entry.id)!.archived).toBeNull();
    expect(fileState(entry).current!.id).not.toBe(first);
  });

  it("leaves a trashed file alone when only its name changed", async () => {
    const { drive, entry } = await driveWithFile();
    const renamed = { ...edit(entry.id, null), picked: null, name: "Neu.txt" };

    await drive.trashBranch(entry.id, TRASHED);

    await expect(
      applyFinderChange(drive, renamed as FinderChange),
    ).rejects.toThrow("notFound");
    expect(drive.pages.get(entry.id)!.archived).toBe(TRASHED);
  });

  it("only takes an id as the base", () => {
    const id = crypto.randomUUID();
    const request = { request: 1, ...edit(id, id) };

    expect(checkedRequest(request)).toMatchObject({ base: id });
    expect(checkedRequest({ ...request, base: "../x" })).toBeNull();
  });
});
