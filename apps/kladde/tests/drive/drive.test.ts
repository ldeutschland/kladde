import { beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  parts: new Map<
    string,
    { bytes: Uint8Array; headers: Record<string, string> }
  >(),
  calls: [] as [string, Record<string, unknown>][],
  answers: new Map<string, unknown>(),
  failUploads: false,
}));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    native.calls.push([name, args]);
    if (name === "load_state") return new ArrayBuffer(0);
    if (name === "forget_notes") return args.ids;

    return native.answers.get(name);
  }),
  rawCommand: vi.fn(
    async (name: string, body: Uint8Array, headers: Record<string, string>) => {
      if (name !== "drive_add_part") throw Error("Unknown command");
      if (native.failUploads) throw Error("Upload failed");
      const id = crypto.randomUUID();

      native.parts.set(id, { bytes: body, headers });

      return id;
    },
  ),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { FILE_PART_BYTES } = await import("../../src/files/attachments");
const { MAX_FILE_BYTES, fileState } = await import("../../src/drive/revisions");
const {
  addFile,
  connectDrive,
  createFolder,
  driveItem,
  driveName,
  mergeTwins,
  moveItem,
  openDrive,
  replaceFile,
} = await import("../../src/drive/drive");
const { removeItems } = await import("../../src/drive/removing");

async function drive() {
  return Notebook.create("Drive", "drive");
}

beforeEach(() => {
  native.parts.clear();
  native.calls.length = 0;
  native.answers.clear();
  native.failUploads = false;
});

function oversized(name: string) {
  const size = MAX_FILE_BYTES + 1;

  return { name, size, type: "", lastModified: 0 } as File;
}

function called(name: string) {
  return native.calls
    .filter(([called]) => called === name)
    .map(([, args]) => args);
}

describe("drive", () => {
  it("keeps a drive root apart from notebooks", async () => {
    const book = await drive();

    expect(book.manifest.kind).toBe("drive");
    expect(book.record(book.manifest).kind).toBe("drive");
  });

  it("uploads a file as raw parts and lists it with its details", async () => {
    const book = await drive();
    const folder = createFolder(book, "Rechnungen", null);
    const content = new Uint8Array(FILE_PART_BYTES + 3).fill(9);
    const file = new File([content], "scan.pdf", {
      type: "application/pdf",
      lastModified: 1_700_000_000_000,
    });
    const entry = await addFile(book, file, folder.id);
    const state = fileState(entry);
    const item = driveItem(book.pages.get(entry.id)!);

    expect(state.current?.parts.length).toBe(2);
    expect(state.current?.base).toBeNull();
    expect(item).toMatchObject({
      kind: "file",
      name: "scan.pdf",
      parent: folder.id,
      size: content.length,
      type: "application/pdf",
      modified: 1_700_000_000_000,
    });
    expect(book.pages.get(entry.id)?.revision).toBe(state.current?.id);

    for (const part of state.current!.parts)
      expect(native.parts.get(part)?.headers).toEqual({
        "kladde-space": book.id,
        "kladde-doc": entry.id,
      });
  });

  it("stores an empty file as one empty part", async () => {
    const book = await drive();
    const entry = await addFile(book, new File([], "leer.txt"), null);

    expect(fileState(entry).current).toMatchObject({ size: 0 });
    expect(fileState(entry).current?.parts.length).toBe(1);
  });

  it("refuses a file over the size limit before listing it", async () => {
    const book = await drive();
    const known = book.pages.size;

    await expect(addFile(book, oversized("riesig.bin"), null)).rejects.toThrow(
      "File too large",
    );
    expect(book.pages.size).toBe(known);
    expect(native.parts.size).toBe(0);
  });

  it("erases a file whose upload failed instead of leaving it empty", async () => {
    const book = await drive();

    native.failUploads = true;

    await expect(
      addFile(book, new File(["inhalt"], "kaputt.txt"), null),
    ).rejects.toThrow("Upload failed");

    const listed = [...book.pages.values()].filter(
      (page) => page.title === "kaputt.txt",
    );

    expect(listed).toHaveLength(0);
  });

  it("erases a file that is deleted while it is still being added", async () => {
    const book = await drive();
    const adding = addFile(book, new File(["inhalt"], "weg.txt"), null);
    const listed = [...book.pages.values()].find(
      (page) => page.title === "weg.txt",
    )!;
    const erased = removeItems(book, [listed.id], 7);

    await expect(adding).rejects.toThrow();
    expect(await erased).toEqual([listed.id]);
    expect(book.pages.has(listed.id)).toBe(false);
  });

  it("builds a replaced file on its current revision", async () => {
    const book = await drive();
    const entry = await addFile(book, new File(["eins"], "a.txt"), null);
    const first = fileState(entry).current!;
    const second = await replaceFile(
      book,
      entry.id,
      new File(["zwei!"], "a.txt"),
    );

    expect(second.base).toBe(first.id);
    expect(fileState(entry).current?.id).toBe(second.id);
    expect(book.pages.get(entry.id)).toMatchObject({
      size: 5,
      revision: second.id,
    });
  });

  it("moves items only into folders and never into themselves", async () => {
    const book = await drive();
    const outer = createFolder(book, "Außen", null);
    const inner = createFolder(book, "Innen", outer.id);
    const entry = await addFile(book, new File(["x"], "x.txt"), null);

    moveItem(book, entry.id, inner.id);
    expect(book.pages.get(entry.id)?.parent).toBe(inner.id);
    expect(() => moveItem(book, outer.id, inner.id)).toThrow();
    expect(() => moveItem(book, inner.id, entry.id)).toThrow();
  });

  it("cleans names from files and from other devices", async () => {
    expect(driveName("  a/b‮c.txt  ")).toBe("a-bc.txt");
    expect(driveName("\u0000")).toBe("Datei");
    expect(driveName("é")).toBe("é");

    const book = await drive();
    const entry = await addFile(book, new File(["x"], "x.txt"), null);
    const page = book.pages.get(entry.id)!;

    expect(
      driveItem({
        ...page,
        title: "böse‮txt.exe",
        size: -4,
        type: "<b>",
        modified: 1e30,
      }),
    ).toMatchObject({ name: "bösetxt.exe", size: 0, type: "", modified: 0 });
    expect(driveItem({ ...page, kind: "page" })).toBeNull();
  });

  it("creates a drive when this device has none", async () => {
    native.answers.set("drive_status", { local: null, stray: [] });

    const { drive: created, adopted } = await openDrive();

    expect(created.manifest.kind).toBe("drive");
    expect(adopted).toBe(0);
    expect(called("adopt_drives")).toEqual([]);
  });

  it("folds adopted top folders into folders of the same name", async () => {
    const book = await drive();
    const kept = createFolder(book, "Fotos", null);
    const twin = createFolder(book, "fotos", null);
    const fresh = createFolder(book, "Neu", null);
    const entry = await addFile(book, new File(["x"], "strand.jpg"), twin.id);

    await mergeTwins(book, [twin.id, fresh.id, entry.id]);

    expect(book.pages.get(entry.id)?.parent).toBe(kept.id);
    expect(book.pages.get(twin.id)?.archived).not.toBeNull();
    expect(book.pages.get(fresh.id)?.archived).toBeNull();
    expect(book.pages.get(kept.id)?.archived).toBeNull();
  });

  it("joins the drive already on the account instead of adding a second", async () => {
    const book = await drive();
    const remote = crypto.randomUUID();

    native.answers.set("sync_choices", [
      {
        id: remote,
        title: "Drive",
        local: false,
        remote: true,
        excluded: false,
        primary: false,
        drive: true,
      },
    ]);

    expect(await connectDrive(book)).toBe(true);
    expect(called("remote_spaces")).toEqual([]);
    expect(called("sync_now")).toEqual([{ space: remote }]);
  });

  it("links its own drive when the account has none", async () => {
    const book = await drive();

    native.answers.set("sync_choices", []);

    expect(await connectDrive(book)).toBe(false);
    expect(called("remote_spaces")).toEqual([{ link: book.id }]);
    expect(called("sync_now")).toEqual([{ space: book.id }]);
  });
});
