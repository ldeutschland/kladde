import { beforeEach, describe, expect, it, vi } from "vitest";

const KNOWN_SPACE = vi.hoisted(() => "known-space");

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "spaces" ? [[KNOWN_SPACE, "Bekannt"]] : undefined,
  ),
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

const { MAX_TITLE, Notebook } = await import("../../src/notebook/notebook");
const { blocks, writeMarkdown } = await import("../../src/notebook/content");
const { plainText } = await import("../support/plainContent");
const {
  INVALID,
  NOT_FOUND,
  appendToPage,
  bookFor,
  saveQuickNote,
  savePage,
  shownEntry,
} = await import("../../src/appShortcuts/shortcutPages");

type Book = InstanceType<typeof Notebook>;
type Entry = Book["manifest"];

let book: Book;

function textOf(entry: Entry) {
  return plainText(blocks(entry));
}

function searchText(entry: Entry) {
  return entry.doc.getMap("meta").get("text");
}

function entryOf(id: string) {
  const entry = book.entries.get(id);

  if (!entry) throw Error("No entry " + id);

  return entry;
}

beforeEach(async () => {
  book = await Notebook.create("Buch");
});

describe("notebooks for Shortcuts", () => {
  it("open only the notebook in view or one this device knows", async () => {
    const other = await Notebook.create("Anderes");
    const open = vi.spyOn(Notebook, "open").mockResolvedValue(other);

    expect(await bookFor(book, null)).toBe(book);
    expect(await bookFor(book, book.id)).toBe(book);
    expect(await bookFor(book, KNOWN_SPACE)).toBe(other);
    await expect(bookFor(book, "elsewhere")).rejects.toThrow(NOT_FOUND);
    expect(open).toHaveBeenCalledExactlyOnceWith(KNOWN_SPACE);
    open.mockRestore();
  });
});

describe("pages for Shortcuts", () => {
  it("are only listed pages, rows and databases", async () => {
    const page = book.add("Reise", "page");
    const database = book.add("Aufgaben", "database");
    const row = book.add("Packen", "row", database.id);
    const chat = book.add("Frage", "chat");
    const trashed = book.add("Alt", "page");

    await book.change(trashed.id, { archived: Date.now() });

    for (const shown of [page, database, row])
      expect(await shownEntry(book, shown.id)).toBe(shown);

    for (const id of [chat.id, trashed.id, crypto.randomUUID()])
      await expect(shownEntry(book, id)).rejects.toThrow(NOT_FOUND);
  });

  it("get the trimmed text below their blocks and an updated search text", async () => {
    const page = book.add("Reise", "page");

    writeMarkdown(page, "Erste Zeile");

    const info = await appendToPage(book, page.id, "  Neu dazu \n");

    expect(textOf(page)).toBe("Erste Zeile\n\nNeu dazu");
    expect(searchText(page)).toBe("Erste Zeile\n\nNeu dazu");
    expect(info).toEqual({
      space: book.id,
      id: page.id,
      title: "Reise",
      kind: "page",
      book: "Buch",
    });
  });

  it("refuse text for a database", async () => {
    const database = book.add("Aufgaben", "database");

    await expect(appendToPage(book, database.id, "Neu")).rejects.toThrow(
      INVALID,
    );
    expect(blocks(database)).toEqual([]);
  });
});

describe("saving from Shortcuts", () => {
  it("files a quick note as a row titled by its first line within the limit", async () => {
    const long = "x".repeat(MAX_TITLE + 50);
    const note = await saveQuickNote(book, "  Einkauf\nMilch  ");
    const capped = await saveQuickNote(book, long + "\nRest");
    const row = book.pages.get(note.id);

    expect(note).toMatchObject({ kind: "row", title: "Einkauf" });
    expect(book.pages.get(row?.parent ?? "")?.kind).toBe("database");
    expect(textOf(entryOf(note.id))).toBe("Einkauf\nMilch");
    expect(capped.title).toBe(long.slice(0, MAX_TITLE));
    expect(book.pages.get(capped.id)?.parent).toBe(row?.parent);
  });

  it("never cuts an emoji in half at the end of a long first line", async () => {
    const kept = "x".repeat(MAX_TITLE - 1);
    const note = await saveQuickNote(book, kept + "😀 und mehr\nRest");

    expect(note.title).toBe(kept);
    expect(book.pages.get(note.id)?.title.isWellFormed()).toBe(true);
  });

  it("creates a page with a trimmed title and no blocks for blank text", async () => {
    const saved = await savePage(book, "  Plan  ", "   ");
    const page = entryOf(saved.id);

    expect(saved).toMatchObject({ kind: "page", title: "Plan" });
    expect(blocks(page)).toEqual([]);
    expect(searchText(page)).toBeUndefined();
  });
});
