import { beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  calls: [] as [string, Record<string, unknown>][],
  answers: new Map<string, unknown>(),
}));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    native.calls.push([name, args]);
    if (name === "load_state") return new ArrayBuffer(0);

    return native.answers.get(name);
  }),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, addVersion } = await import("../../src/drive/drive");
const { fileState } = await import("../../src/drive/revisions");
const { deleteVersions, restoreVersion } =
  await import("../../src/drive/versionActions");

function asked(name: string) {
  return native.calls.filter(([called]) => called === name).map(([, a]) => a);
}

beforeEach(() => {
  native.calls.length = 0;
  native.answers.clear();
});

async function twoVersions() {
  const drive = await Notebook.create("Drive", "drive");
  const entry = await addFile(drive, new File(["eins"], "a.txt"), null);
  const first = fileState(entry).current!;
  const second = await addVersion(drive, entry.id, new File(["zwei"], "a.txt"));

  return { drive, entry, first, second };
}

describe("restoring a version", () => {
  it("fetch its parts first and build on the current version", async () => {
    const { drive, entry, first, second } = await twoVersions();
    const restored = await restoreVersion(drive, entry.id, first);

    expect(asked("drive_fetch_revision")).toEqual([
      { space: drive.id, doc: entry.id, revision: first.id },
    ]);
    expect(restored.parts).toEqual(first.parts);
    expect(restored.sha256).toEqual(first.sha256);
    expect(restored.base).toBe(second.id);
    expect(fileState(entry).current?.id).toBe(restored.id);
    expect(drive.pages.get(entry.id)?.revision).toBe(restored.id);
  });

  it("stop when the parts cannot be fetched", async () => {
    const { drive, entry, first, second } = await twoVersions();
    const failing = vi.mocked(
      (await import("../../src/platform/native")).command,
    );

    failing.mockImplementationOnce(async () => undefined);
    failing.mockImplementationOnce(async () => {
      throw Error("Download failed");
    });

    await expect(restoreVersion(drive, entry.id, first)).rejects.toThrow(
      "Download failed",
    );
    expect(fileState(entry).current?.id).toBe(second.id);
  });
});

describe("deleting versions", () => {
  it("ask the device and keep only well-formed ids", async () => {
    const { drive, entry, first } = await twoVersions();

    native.answers.set("drive_delete_versions", [first.id, "nope", 7]);
    const removed = await deleteVersions(drive, entry.id, first.id);

    expect(asked("drive_delete_versions")).toEqual([
      { space: drive.id, doc: entry.id, revision: first.id },
    ]);
    expect(removed).toEqual([first.id]);
  });
});
