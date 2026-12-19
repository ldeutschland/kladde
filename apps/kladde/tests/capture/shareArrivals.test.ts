import { beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  replies: new Map<string, (args: Record<string, unknown>) => unknown>(),
  finished: [] as string[],
}));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    if (name === "finish_shared_drive_item")
      native.finished.push(String(args.id));
    const reply = native.replies.get(name);

    return reply ? reply(args) : undefined;
  }),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));
vi.mock("../../src/notebook/content", async (importOriginal) =>
  (await import("../support/plainContent")).plainContent(
    await importOriginal(),
  ),
);
vi.mock("../../src/notebook/pageMarkdown", async (importOriginal) =>
  (await import("../support/plainContent")).plainPageMarkdown(
    await importOriginal(),
  ),
);

const { Notebook } = await import("../../src/notebook/notebook");
const { blocks } = await import("../../src/notebook/content");
const { plainText } = await import("../support/plainContent");
const { translator } = await import("../../src/locale/locale");
const { batches, fileBatch } = await import("../../src/capture/shareArrivals");

type Book = InstanceType<typeof Notebook>;
type Desk = Parameters<typeof fileBatch>[0];
type Item = Parameters<typeof fileBatch>[1][number];

const BATCH = "5a2f0c1e-8d3b-4f6a-9c7e-1b2d3e4f5a6b";
const PART = "9e8d7c6b-5a49-4382-a716-151413121110";
const HASH = "ab".repeat(32);

let book: Book;

function desk(changes: Partial<Desk> = {}): Desk {
  return {
    book,
    t: translator("de"),
    drive: async () => book,
    driveOff: async () => false,
    books: new Map(),
    attempts: new Map(),
    driveWaiting: false,
    later: false,
    ...changes,
  };
}

function item(
  place: Item["share"]["place"],
  changes: Partial<Item["share"]> = {},
  id = crypto.randomUUID(),
): Item {
  return {
    id,
    name: "Bild.png",
    type: "image/png",
    size: 4,
    modified: 0,
    share: {
      content: "text",
      batch: BATCH,
      index: 0,
      title: "Einkauf",
      place,
      ...changes,
    },
  };
}

function textOf(id: string) {
  const entry = book.entries.get(id);

  if (!entry) throw Error("No entry " + id);

  return plainText(blocks(entry));
}

function reply(
  name: string,
  answer: (args: Record<string, unknown>) => unknown,
) {
  native.replies.set(name, answer);
}

beforeEach(async () => {
  native.replies.clear();
  native.finished.length = 0;
  book = await Notebook.create("Buch");
});

describe("shared batches", () => {
  it("group by batch and keep the order they were shared in", () => {
    const later = item({ kind: "quickNotes", space: null }, { index: 1 });
    const first = item({ kind: "quickNotes", space: null }, { index: 0 });
    const other = item(
      { kind: "quickNotes", space: null },
      { batch: crypto.randomUUID() },
    );

    expect(batches([later, other, first])).toEqual([[first, later], [other]]);
  });
});

describe("filing shared text", () => {
  it("appends to the chosen page once, even when the batch runs again", async () => {
    const page = book.add("Projekt", "page");
    const shared = item({ kind: "page", space: book.id, id: page.id });

    reply("shared_text", () => "Milch kaufen");
    const filed = await fileBatch(desk(), [shared]);

    expect(filed).toMatchObject({ id: page.id, place: "Projekt", count: 1 });
    expect(textOf(page.id)).toBe("Milch kaufen");
    expect(native.finished).toEqual([shared.id]);

    await fileBatch(desk(), [shared]);
    expect(textOf(page.id)).toBe("Milch kaufen");
    expect(page.doc.getMap("meta").get("text")).toBe("Milch kaufen");
  });

  it("falls back to quick notes when the page is gone", async () => {
    const page = book.add("Alt", "page");

    await book.trashBranch(page.id, Date.now());
    reply("shared_text", () => "Notiz");
    const filed = await fileBatch(desk(), [
      item({ kind: "page", space: book.id, id: page.id }),
    ]);

    const row = book.pages.get(BATCH);

    expect(row?.kind).toBe("row");
    expect(filed?.place).toBe(book.pages.get(row?.parent ?? "")?.title);
    expect(textOf(BATCH)).toBe("Notiz");
  });

  it("starts a new page titled by the share in a notebook", async () => {
    reply("shared_text", () => "Erste Zeile");
    const filed = await fileBatch(desk(), [
      item({ kind: "notebook", space: book.id }),
    ]);

    expect(book.pages.get(BATCH)).toMatchObject({
      kind: "page",
      title: "Einkauf",
      parent: null,
    });
    expect(filed).toMatchObject({ place: "Buch", kind: "page" });
  });

  it("adds a row to a chosen database", async () => {
    const database = book.add("Lesestoff", "database");

    reply("shared_text", () => "Zum Lesen");
    const filed = await fileBatch(desk(), [
      item({ kind: "database", space: book.id, id: database.id }),
    ]);

    expect(book.pages.get(BATCH)).toMatchObject({
      kind: "row",
      parent: database.id,
    });
    expect(filed?.place).toBe("Lesestoff");
  });
});

describe("filing shared files into pages", () => {
  it("puts every file of one share into the same new page in order", async () => {
    const place = { kind: "notebook" as const, space: book.id };
    const first = item(place, { content: "file", title: "2 Dateien" });
    const second = {
      ...item(place, { content: "file", index: 1, title: "2 Dateien" }),
      name: "Plan.pdf",
      type: "application/pdf",
    };
    const imported: string[] = [];

    reply("share_import_attachment", (args) => {
      imported.push(`${args.id}>${args.doc}`);

      return { parts: [PART], sha256: [HASH], size: 4 };
    });
    const filed = await fileBatch(desk(), [first, second]);
    const kinds = blocks(book.entries.get(BATCH)!).map((block) => block.type);

    expect(imported).toEqual([`${first.id}>${BATCH}`, `${second.id}>${BATCH}`]);
    expect(kinds).toEqual(["image", "file"]);
    expect(filed).toMatchObject({ count: 2, place: "Buch" });
  });

  it("drops a file the app cannot read and keeps going", async () => {
    const place = { kind: "notebook" as const, space: book.id };
    const broken = item(place, { content: "file" });
    const good = item(place, { content: "file", index: 1 });

    reply("share_import_attachment", (args) => {
      if (args.id === broken.id) throw Error("Shared file unreadable");

      return { parts: [PART], sha256: [HASH], size: 4 };
    });
    const filed = await fileBatch(desk(), [broken, good]);

    expect(native.finished).toEqual([broken.id, good.id]);
    expect(filed?.count).toBe(1);
  });
});

describe("filing shared clips", () => {
  const inbound = {
    clip: {
      url: "https://example.org/artikel",
      title: "Artikel",
      site: "example.org",
      byline: "",
      published: "",
      markdown: "Haupttext",
      images: [],
    },
    files: [],
  };

  it("waits on a passing network problem and then saves the link", async () => {
    const page = book.add("Lesen", "page");
    const shared = item(
      { kind: "page", space: book.id, id: page.id },
      { content: "clip" },
    );
    const table = desk();

    reply("shared_clip", (args) => {
      if (!args.plain) throw Error("retry:Network unavailable");

      return { ...inbound, clip: { ...inbound.clip, markdown: "" } };
    });

    for (let tried = 0; tried < 3; tried += 1) {
      expect(await fileBatch(table, [shared])).toBeNull();
      expect(table.later).toBe(true);
    }

    expect(native.finished).toEqual([]);
    expect(await fileBatch(table, [shared])).toMatchObject({ count: 1 });
    expect(textOf(page.id)).toBe("[Artikel](<https://example.org/artikel>)");
  });

  it("turns into a row with clip fields in a chosen database", async () => {
    const database = book.add("Lesestoff", "database");

    reply("shared_clip", () => inbound);
    const filed = await fileBatch(desk(), [
      item(
        { kind: "database", space: book.id, id: database.id },
        { content: "clip" },
      ),
    ]);

    expect(book.pages.get(BATCH)).toMatchObject({
      kind: "row",
      parent: database.id,
      title: "Artikel",
    });
    expect(filed?.place).toBe("Lesestoff");
  });
});

describe("filing shared files into the Drive", () => {
  it("uses the chosen folder and the inbox when it is gone", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const folder = drive.add("Belege", "folder");
    const stored: (string | null)[] = [];

    reply("drive_import_shared", (args) => {
      stored.push(drive.pages.get(String(args.doc))?.parent ?? null);

      return { parts: [PART], sha256: [HASH], size: 4 };
    });
    const table = desk({ drive: async () => drive });
    const place = { kind: "folder" as const, space: drive.id, id: folder.id };
    const filed = await fileBatch(table, [item(place, { content: "file" })]);

    expect(stored).toEqual([folder.id]);
    expect(filed).toMatchObject({ id: folder.id, place: "Belege" });

    await drive.trashBranch(folder.id, Date.now());
    await fileBatch(table, [item(place, { content: "file" })]);
    expect(drive.pages.get(stored[1] ?? "")?.title).toBe("Eingang");
  });

  it("waits while the Drive is turned off", async () => {
    const table = desk({ driveOff: async () => true });

    expect(
      await fileBatch(table, [
        item({ kind: "driveInbox" }, { content: "file" }),
      ]),
    ).toBeNull();
    expect(table.driveWaiting).toBe(true);
    expect(native.finished).toEqual([]);
  });
});
