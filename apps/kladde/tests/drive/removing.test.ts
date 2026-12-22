import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Notebook, Page } from "../../src/notebook/notebook";

const native = vi.hoisted(() => ({
  states: new Map<string, string>(),
  forgotten: [] as string[],
  batches: [] as number[],
  asked: [] as unknown[],
  broken: false,
}));

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(async (name: string, args: Record<string, unknown>) => {
    if (name === "forget") native.forgotten.push(String(args.id));
    if (name !== "drive_file_states") return undefined;
    if (native.broken) throw Error("unavailable");
    const files = args.files as { doc: string }[];

    native.batches.push(files.length);
    native.asked.push(args.onlyNew);

    return files.map((file) => [file.doc, native.states.get(file.doc)]);
  }),
}));

const { removeItems } = await import("../../src/drive/removing");
const { whileAdding } = await import("../../src/drive/adding");

const DRIVE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const FOLDER = "1b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d";
const WAITING = "2c3d4e5f-6071-4b2c-9d3e-4f5a6b7c8d9e";
const SYNCED = "3d4e5f60-7182-4c3d-8e4f-5a6b7c8d9e0f";
const EMPTY = "4e5f6071-8293-4d4e-9f50-6b7c8d9e0f1a";
const OLD = "5f607182-93a4-4e5f-8061-7c8d9e0f1a2b";
const REVISION = "60718293-a4b5-4f60-9172-8d9e0f1a2b3c";
const MANY = 12_000;
const BATCH = 5_000;

function page(id: string, kind: Page["kind"], changes: Partial<Page> = {}) {
  return {
    id,
    title: id,
    kind,
    parent: null,
    archived: null,
    updated: 0,
    ...changes,
  } as Page;
}

function file(id: string, changes: Partial<Page> = {}) {
  return page(id, "file", {
    parent: FOLDER,
    revision: REVISION,
    ...changes,
  } as Partial<Page>);
}

function fakeDrive(pages: Page[]) {
  const listed = new Map(pages.map((item) => [item.id, item]));
  const branch = (id: string) => [
    id,
    ...[...listed.values()]
      .filter((item) => item.parent === id)
      .map((item) => item.id),
  ];
  const drive = {
    id: DRIVE,
    pages: Object.assign(listed, { whole: async () => undefined }),
    branch,
    trashBranch: async (id: string, archived: number | null) => {
      for (const inside of branch(id))
        if (!listed.get(inside)?.archived)
          listed.set(inside, { ...(listed.get(inside) as Page), archived });
    },
    eraseMany: async (ids: string[]) => {
      for (const id of ids) {
        native.forgotten.push(id);
        listed.delete(id);
      }
    },
  } as unknown as Notebook;

  return { drive, listed };
}

beforeEach(() => {
  native.states.clear();
  native.forgotten.length = 0;
  native.batches.length = 0;
  native.asked.length = 0;
  native.broken = false;
});

describe("removing Drive items", () => {
  it("erases unfinished files for good and puts the rest into the trash", async () => {
    const { drive, listed } = fakeDrive([
      page(FOLDER, "folder"),
      file(WAITING),
      file(SYNCED),
      file(EMPTY, { revision: undefined } as Partial<Page>),
    ]);

    native.states.set(WAITING, "waiting");
    native.states.set(SYNCED, "synced");

    const erased = await whileAdding(EMPTY, () =>
      removeItems(drive, [FOLDER], 7),
    );

    expect(erased.sort()).toEqual([EMPTY, WAITING].sort());
    expect(native.forgotten.sort()).toEqual([EMPTY, WAITING].sort());
    expect(listed.has(WAITING) || listed.has(EMPTY)).toBe(false);
    expect(listed.get(FOLDER)?.archived).toBe(7);
    expect(listed.get(SYNCED)?.archived).toBe(7);
  });

  it("trashes a file another device is still adding", async () => {
    const { drive, listed } = fakeDrive([
      page(FOLDER, "folder"),
      file(EMPTY, { revision: undefined }),
    ]);

    expect(await removeItems(drive, [FOLDER], 7)).toEqual([]);
    expect(native.forgotten).toEqual([]);
    expect(listed.get(EMPTY)?.archived).toBe(7);
  });

  it("only asks for new files that never reached the server", async () => {
    const { drive } = fakeDrive([page(FOLDER, "folder"), file(SYNCED)]);

    await removeItems(drive, [FOLDER], 7);

    expect(native.asked).toEqual([true]);
  });

  it("keeps files that exist elsewhere or only here in the trash", async () => {
    const cloud = WAITING;
    const local = SYNCED;
    const { drive, listed } = fakeDrive([
      page(FOLDER, "folder"),
      file(cloud),
      file(local),
    ]);

    native.states.set(cloud, "cloud");
    native.states.set(local, "local");

    expect(await removeItems(drive, [FOLDER], 7)).toEqual([]);
    expect(native.forgotten).toEqual([]);
    expect(listed.get(cloud)?.archived).toBe(7);
    expect(listed.get(local)?.archived).toBe(7);
  });

  it("trashes instead of erasing when the upload state is unknown", async () => {
    const { drive, listed } = fakeDrive([file(WAITING, { parent: null })]);

    native.broken = true;

    expect(await removeItems(drive, [WAITING], 7)).toEqual([]);
    expect(listed.get(WAITING)?.archived).toBe(7);
  });

  it("leaves files that were already in the trash alone", async () => {
    const { drive, listed } = fakeDrive([
      page(FOLDER, "folder"),
      file(OLD, { archived: 3 }),
    ]);

    native.states.set(OLD, "waiting");

    expect(await removeItems(drive, [FOLDER], 7)).toEqual([]);
    expect(listed.get(OLD)?.archived).toBe(3);
  });

  it("asks for upload states in bounded batches", async () => {
    const ids = Array.from(
      { length: MANY },
      (_, index) =>
        `00000000-0000-4000-8000-${String(index).padStart(12, "0")}`,
    );
    const { drive } = fakeDrive([
      page(FOLDER, "folder"),
      ...ids.map((id) => file(id)),
    ]);

    await removeItems(drive, [FOLDER], 7);

    expect(native.batches).toEqual([BATCH, BATCH, MANY - 2 * BATCH]);
  });
});
