import { describe, expect, it, vi } from "vitest";
import type { Notebook, Page } from "../../src/notebook/notebook";
import { fixedDriveId } from "../../src/drive/fixedDriveFolders";

const native = vi.hoisted(() => ({
  states: new Map<string, string>(),
  forgotten: [] as string[],
}));

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(async (name: string, args: Record<string, unknown>) => {
    if (name === "forget") native.forgotten.push(String(args.id));
    if (name !== "drive_file_states") return undefined;
    const files = args.files as { doc: string }[];

    return files.map((file) => [file.doc, native.states.get(file.doc)]);
  }),
}));

const { applyFinderChange, checkedRequest, finderError } =
  await import("../../src/drive/finderRequests");

const DRIVE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const FOLDER = "1b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d";
const FILE = "2c3d4e5f-6071-4b2c-9d3e-4f5a6b7c8d9e";
const REVISION = "4e5f6071-8293-4d4e-9f50-6b7c8d9e0f1a";
const TOKEN = "3d4e5f60-7182-4c3d-8e4f-5a6b7c8d9e0f";
const INBOX = fixedDriveId(DRIVE, "inbox") as string;

function page(id: string, kind: Page["kind"], changes: Partial<Page> = {}) {
  return {
    id,
    title: id === FILE ? "Brief.txt" : "Belege",
    kind,
    parent: null,
    order: 0,
    icon: "",
    favorite: false,
    archived: null,
    updated: 0,
    cover: "",
    wide: false,
    ...changes,
  } as Page;
}

function fakeDrive(pages: Page[]) {
  const trashed: string[] = [];
  const erased: string[] = [];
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
    change: async (id: string, patch: Partial<Page>) => {
      listed.set(id, { ...(listed.get(id) as Page), ...patch });
    },
    trashBranch: async (id: string, archived: number | null) => {
      if (archived !== null) trashed.push(id);
      for (const inside of branch(id))
        listed.set(inside, { ...(listed.get(inside) as Page), archived });
    },
    erase: async (ids: string[], remove: (id: string) => Promise<unknown>) => {
      for (const id of ids) {
        await remove(id);
        listed.delete(id);
        erased.push(id);
      }
    },
    flush: async () => undefined,
  } as unknown as Notebook;

  return { drive, listed, trashed, erased };
}

function picked() {
  return {
    token: TOKEN,
    name: "Brief.txt",
    type: "text/plain",
    size: 5,
    modified: 1700000000000,
    folders: [],
  };
}

describe("requests from the Finder", () => {
  it("reads well-formed requests", () => {
    expect(
      checkedRequest({
        request: 3,
        action: "createFolder",
        parent: null,
        name: "Belege",
      }),
    ).toEqual({
      request: 3,
      action: "createFolder",
      parent: null,
      name: "Belege",
    });
    expect(
      checkedRequest({
        request: 4,
        action: "update",
        id: FILE,
        name: null,
        moved: true,
        parent: FOLDER,
        picked: null,
      }),
    ).toMatchObject({ action: "update", moved: true, parent: FOLDER });
    expect(
      checkedRequest({
        request: 5,
        action: "createFile",
        parent: FOLDER,
        picked: picked(),
      }),
    ).toMatchObject({ action: "createFile", picked: { token: TOKEN } });
  });

  it("refuses malformed requests", () => {
    expect(checkedRequest(null)).toBeNull();
    expect(checkedRequest({ action: "trash", id: FILE })).toBeNull();
    expect(
      checkedRequest({ request: 1, action: "explode", id: FILE }),
    ).toBeNull();
    expect(
      checkedRequest({ request: 1, action: "trash", id: "../etc" }),
    ).toBeNull();
    expect(
      checkedRequest({
        request: 1,
        action: "createFolder",
        parent: "root",
        name: "x",
      }),
    ).toBeNull();
    expect(
      checkedRequest({
        request: 1,
        action: "createFolder",
        parent: null,
        name: " ",
      }),
    ).toBeNull();
    expect(
      checkedRequest({
        request: 1,
        action: "createFile",
        parent: null,
        picked: { ...picked(), token: "nope" },
      }),
    ).toBeNull();
  });

  it("moves and renames an item", async () => {
    const { drive, listed } = fakeDrive([
      page(FOLDER, "folder"),
      page(FILE, "file"),
    ]);

    await applyFinderChange(drive, {
      action: "update",
      id: FILE,
      name: "Neu.txt",
      moved: true,
      parent: FOLDER,
      picked: null,
    });

    expect(listed.get(FILE)).toMatchObject({
      parent: FOLDER,
      title: "Neu.txt",
    });
  });

  it("refuses a target that is not a live folder", async () => {
    const { drive } = fakeDrive([
      page(FOLDER, "folder", { archived: 5 }),
      page(FILE, "file"),
    ]);
    const move = {
      action: "update" as const,
      id: FILE,
      name: null,
      moved: true,
      parent: FOLDER,
      picked: null,
    };

    await expect(applyFinderChange(drive, move)).rejects.toThrow("notFound");
    await expect(
      applyFinderChange(drive, {
        action: "createFolder",
        parent: FILE,
        name: "x",
      }),
    ).rejects.toThrow("notFound");
  });

  it("puts a deleted item into the trash once", async () => {
    const { drive, trashed } = fakeDrive([
      page(FILE, "file"),
      page(FOLDER, "folder", { archived: 5 }),
    ]);

    await applyFinderChange(drive, { action: "trash", id: FILE });
    await applyFinderChange(drive, { action: "trash", id: FOLDER });

    expect(trashed).toEqual([FILE]);
  });

  it("leaves the fixed inbox folder where it is", async () => {
    const { drive, trashed } = fakeDrive([page(INBOX, "folder")]);
    const rename = {
      action: "update" as const,
      id: INBOX,
      name: "Anders",
      moved: false,
      parent: null,
      picked: null,
    };

    await expect(applyFinderChange(drive, rename)).rejects.toThrow("invalid");
    await expect(
      applyFinderChange(drive, { action: "trash", id: INBOX }),
    ).rejects.toThrow("invalid");
    expect(trashed).toEqual([]);
  });

  it("reads requests to put back and to erase", () => {
    expect(
      checkedRequest({
        request: 6,
        action: "restore",
        id: FILE,
        parent: FOLDER,
        name: null,
      }),
    ).toEqual({
      request: 6,
      action: "restore",
      id: FILE,
      parent: FOLDER,
      name: null,
    });
    expect(checkedRequest({ request: 7, action: "erase", id: FILE })).toEqual({
      request: 7,
      action: "erase",
      id: FILE,
    });
  });

  it("erases a deleted file that has not finished uploading", async () => {
    const { drive, listed, erased } = fakeDrive([
      page(FILE, "file", { revision: REVISION } as Partial<Page>),
    ]);

    native.states.set(FILE, "waiting");
    await applyFinderChange(drive, { action: "trash", id: FILE });

    expect(erased).toEqual([FILE]);
    expect(native.forgotten).toContain(FILE);
    expect(listed.has(FILE)).toBe(false);
  });

  it("keeps a deleted file that finished uploading in the trash", async () => {
    const { drive, listed, erased } = fakeDrive([
      page(FILE, "file", { revision: REVISION } as Partial<Page>),
    ]);

    native.states.set(FILE, "synced");
    await applyFinderChange(drive, { action: "trash", id: FILE });

    expect(erased).toEqual([]);
    expect(listed.get(FILE)?.archived).toBeTruthy();
  });

  it("puts a file back from the trash where it was dropped", async () => {
    const { drive, listed } = fakeDrive([
      page(FOLDER, "folder"),
      page(FILE, "file", { archived: 5 }),
    ]);

    await applyFinderChange(drive, {
      action: "restore",
      id: FILE,
      parent: FOLDER,
      name: "Zurück.txt",
    });

    expect(listed.get(FILE)).toMatchObject({
      archived: null,
      parent: FOLDER,
      title: "Zurück.txt",
    });
  });

  it("erases a trashed folder with everything in it, but nothing live", async () => {
    const { drive, erased } = fakeDrive([
      page(FOLDER, "folder", { archived: 5 }),
      page(FILE, "file", { archived: 3, parent: FOLDER }),
    ]);

    await applyFinderChange(drive, { action: "erase", id: FOLDER });

    expect(erased.sort()).toEqual([FILE, FOLDER].sort());

    const live = fakeDrive([page(FILE, "file")]);

    await expect(
      applyFinderChange(live.drive, { action: "erase", id: FILE }),
    ).rejects.toThrow("notFound");
    expect(live.erased).toEqual([]);
  });

  it("maps problems to the codes the app understands", () => {
    expect(finderError(Error("notFound"))).toBe("notFound");
    expect(finderError(Error("File too large"))).toBe("tooLarge");
    expect(finderError(Error("Not enough space on this device"))).toBe(
      "noRoom",
    );
    expect(finderError(Error("anything else"))).toBe("failed");
  });
});
