import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Notebook, Page } from "../../src/notebook/notebook";

const native = vi.hoisted(() => ({
  states: new Map<string, string>(),
  calls: [] as [string, Record<string, unknown>][],
  forgotten: [] as string[],
}));

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    native.calls.push([name, args]);
    if (name === "cancel_downloads") return 2;
    if (name !== "drive_file_states") return undefined;
    const files = args.files as { doc: string }[];

    return files.map((file) => [file.doc, native.states.get(file.doc)]);
  }),
}));

vi.mock("../../src/drive/revisions", async (original) => ({
  ...(await original<typeof import("../../src/drive/revisions")>()),
  fileState: (entry: { revisions: string[] }) => ({
    revisions: entry.revisions,
  }),
}));

const { cancelTransfers } = await import("../../src/drive/cancelling");
const { beginImport } = await import("../../src/drive/importProgress");
const { whileAdding } = await import("../../src/drive/adding");

const DRIVE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const FRESH = "2c3d4e5f-6071-4b2c-9d3e-4f5a6b7c8d9e";
const UPDATED = "3d4e5f60-7182-4c3d-8e4f-5a6b7c8d9e0f";
const SYNCED = "4e5f6071-8293-4d4e-9f50-6b7c8d9e0f1a";
const ADDING = "5f607182-93a4-4e5f-8061-7c8d9e0f1a2b";
const ADDED_ELSEWHERE = "8293a4b5-c6d7-4182-9394-0f1a2b3c4d5e";
const TRASHED = "60718293-a4b5-4f60-9172-8d9e0f1a2b3c";
const REVISION = "718293a4-b5c6-4071-8283-9e0f1a2b3c4d";

const VERSIONS: Record<string, string[]> = {
  [FRESH]: ["one"],
  [UPDATED]: ["one", "two"],
  [SYNCED]: ["one"],
};

function file(id: string, changes: Partial<Page> = {}) {
  return {
    id,
    title: id + ".txt",
    kind: "file",
    parent: null,
    archived: null,
    updated: 0,
    revision: REVISION,
    ...changes,
  } as Page;
}

function fakeDrive(pages: Page[]) {
  const listed = new Map(pages.map((item) => [item.id, item]));
  const drive = {
    id: DRIVE,
    pages: Object.assign(listed, {
      whole: async () => undefined,
      setAll: (changed: Page[]) =>
        changed.forEach((item) => listed.set(item.id, item)),
    }),
    load: async (id: string) => ({ id, revisions: VERSIONS[id] ?? [] }),
    flush: async () => undefined,
    eraseMany: async (ids: string[]) => {
      for (const id of ids) {
        native.forgotten.push(id);
        listed.delete(id);
      }
    },
  } as unknown as Notebook;

  return { drive, listed };
}

function called(name: string) {
  return native.calls.filter(([called]) => called === name);
}

describe("cancelling every transfer", () => {
  beforeEach(() => {
    native.calls = [];
    native.forgotten = [];
    native.states = new Map([
      [FRESH, "waiting"],
      [UPDATED, "waiting"],
      [SYNCED, "synced"],
      [TRASHED, "waiting"],
    ]);
  });

  it("erases only new files, pauses new versions and stops downloads", async () => {
    const { drive, listed } = fakeDrive([
      file(FRESH),
      file(UPDATED),
      file(SYNCED),
      file(ADDING, { revision: undefined }),
      file(ADDED_ELSEWHERE, { revision: undefined }),
      file(TRASHED, { archived: 1 }),
    ]);

    const cancelled = await whileAdding(ADDING, () => cancelTransfers(drive));

    expect(cancelled).toEqual({ erased: 2, paused: 1, downloads: 2 });
    expect(native.forgotten.sort()).toEqual([ADDING, FRESH].sort());
    expect(called("pause_file_transfer")).toEqual([
      ["pause_file_transfer", { doc: UPDATED, direction: "up" }],
    ]);
    expect(listed.has(UPDATED)).toBe(true);
    expect(listed.has(SYNCED)).toBe(true);
    expect(listed.has(TRASHED)).toBe(true);
    expect(listed.get(ADDED_ELSEWHERE)?.archived).toBeNull();
  });

  it("stops adding files and waits until the adding has ended", async () => {
    const { drive } = fakeDrive([file(SYNCED)]);
    const adding = beginImport();
    let finished = false;

    adding.counted(10);
    const cancelling = cancelTransfers(drive).then(() => (finished = true));

    await Promise.resolve();
    expect(adding.signal.aborted).toBe(true);
    expect(finished).toBe(false);
    expect(called("cancel_downloads")).toHaveLength(0);

    adding.end();
    await cancelling;

    expect(called("cancel_downloads")).toHaveLength(1);
  });
});
