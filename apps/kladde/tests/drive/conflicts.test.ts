import { beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

const native = vi.hoisted(() => ({
  calls: [] as [string, Record<string, unknown>][],
  copying: () => {},
}));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    native.calls.push([name, args]);
    if (name === "load_state") return new ArrayBuffer(0);

    if (name === "drive_copy_part") {
      native.copying();

      return crypto.randomUUID();
    }

    if (name === "platform") return "macos";

    return undefined;
  }),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, addVersion, keepVersion } =
  await import("../../src/drive/drive");
const { fileState, headsOf } = await import("../../src/drive/revisions");
const { conflictName, keepBoth } = await import("../../src/drive/conflicts");

type Book = InstanceType<typeof Notebook>;

beforeEach(() => {
  native.calls.length = 0;

  native.copying = () => {};
});

const DAY = Date.UTC(2026, 11, 4, 12);

function revision(by: "iphone" | null) {
  return {
    id: crypto.randomUUID(),
    name: "x",
    type: "",
    size: 1,
    parts: [],
    sha256: [],
    base: null,
    at: DAY,
    modified: DAY,
    dropped: false,
    by,
  };
}

async function conflicted(book?: Book) {
  const drive = book ?? (await Notebook.create("Drive", "drive"));
  const entry = await addFile(drive, new File(["eins"], "Bericht.txt"), null);
  const first = fileState(entry).current!;
  const ours = await addVersion(drive, entry.id, new File(["zwei"], "x"));
  const files = entry.doc.getMap<Record<string, unknown>>("files");
  const theirsId = crypto.randomUUID();

  files.set(theirsId, {
    ...files.get(ours.id)!,
    at: ours.at - 1,
    by: "iphone",
  });

  return { drive, entry, first, ours, theirs: theirsId };
}

describe("conflict names", () => {
  it("name the device and day between stem and extension", () => {
    expect(
      conflictName("Bericht.pdf", revision("iphone"), "de", "Konflikt"),
    ).toBe("Bericht (Konflikt iPhone 4.12.).pdf");
    expect(conflictName("Bericht.pdf", revision(null), "de", "Konflikt")).toBe(
      "Bericht (Konflikt 4.12.).pdf",
    );
    expect(conflictName(".env", revision(null), "en", "Conflict")).toBe(
      ".env (Conflict Dec 4)",
    );
  });
});

describe("keeping one version", () => {
  it("build on the chosen head and set the others aside", async () => {
    const { drive, entry, ours, theirs } = await conflicted();
    const chosen = fileState(entry).revisions.find((r) => r.id === theirs)!;
    const kept = await keepVersion(drive, entry.id, chosen);
    const state = fileState(entry);

    expect(kept?.base).toBe(theirs);
    expect(kept?.parts).toEqual(chosen.parts);
    expect(state.heads).toEqual([kept?.id]);
    expect(state.revisions.find((r) => r.id === ours.id)?.dropped).toBe(true);
    expect(drive.pages.get(entry.id)?.revision).toBe(kept?.id);
  });

  it("change nothing without a conflict", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const entry = await addFile(drive, new File(["eins"], "a.txt"), null);
    const current = fileState(entry).current!;

    expect(await keepVersion(drive, entry.id, current)).toBeNull();
    expect(fileState(entry).revisions).toHaveLength(1);
  });

  it("lose nothing when two devices choose differently at once", async () => {
    const { drive, entry, ours, theirs } = await conflicted();
    const before = Y.encodeStateAsUpdate(entry.doc);
    const twin = drive.add("Zwilling.txt", "file", null);

    Y.applyUpdate(twin.doc, before);
    const all = fileState(entry).revisions;

    await keepVersion(
      drive,
      entry.id,
      all.find((r) => r.id === ours.id)!,
    );
    await keepVersion(
      drive,
      twin.id,
      all.find((r) => r.id === theirs)!,
    );
    Y.applyUpdate(entry.doc, Y.encodeStateAsUpdate(twin.doc));

    const merged = fileState(entry);
    const heads = merged.revisions.filter((r) => merged.heads.includes(r.id));

    expect(heads).toHaveLength(2);
    expect(heads.map((head) => head.base).sort()).toEqual(
      [ours.id, theirs].sort(),
    );
    expect(headsOf(merged.revisions)).toHaveLength(2);
  });
});

describe("keeping both versions", () => {
  it("copy the other head into a new file next to it", async () => {
    const { drive, entry, ours, theirs } = await conflicted();
    const copies = await keepBoth(drive, entry.id, "de", "Konflikt");
    const copy = drive.pages.get(copies[0].id)!;
    const state = fileState(entry);

    expect(copies).toHaveLength(1);
    expect(copy.title).toMatch(/^Bericht \(Konflikt iPhone \d+\.\d+\.\)\.txt$/);
    expect(copy.parent).toBe(drive.pages.get(entry.id)?.parent ?? null);
    expect(fileState(copies[0]).current?.size).toBe(
      fileState(entry).revisions.find((r) => r.id === theirs)?.size,
    );
    expect(state.heads).toHaveLength(1);
    expect(state.revisions.find((r) => r.id === state.heads[0])?.base).toBe(
      ours.id,
    );
  });

  it("puts the copy at the top when the folder is in the trash", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const folder = drive.add("Ablage", "folder", null);
    const { entry } = await conflicted(drive);

    await drive.change(entry.id, { parent: folder.id });
    drive.pages.set(folder.id, {
      ...drive.pages.get(folder.id)!,
      archived: DAY,
    });
    const copies = await keepBoth(drive, entry.id, "de", "Konflikt");

    expect(copies).toHaveLength(1);
    expect(drive.pages.get(copies[0].id)?.parent).toBeNull();
    expect(fileState(entry).heads).toHaveLength(1);
  });

  it("leaves a version alone that arrives while the copy is made", async () => {
    const { drive, entry, ours, theirs } = await conflicted();
    const files = entry.doc.getMap<Record<string, unknown>>("files");
    const late = crypto.randomUUID();

    native.copying = () => {
      files.set(late, { ...files.get(theirs)!, by: "ipad" });
    };

    const copies = await keepBoth(drive, entry.id, "de", "Konflikt");
    const state = fileState(entry);
    const dropped = (id: string) =>
      state.revisions.find((r) => r.id === id)?.dropped;

    expect(copies).toHaveLength(1);
    expect(dropped(theirs)).toBe(true);
    expect(dropped(late)).toBe(false);
    expect(state.heads).toHaveLength(2);
    expect(state.heads).toContain(late);
    expect(state.heads).not.toContain(ours.id);
  });
});
