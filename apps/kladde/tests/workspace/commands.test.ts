import { afterEach, describe, expect, it, vi } from "vitest";
import type { Notebook as Book, Page } from "../../src/notebook/notebook";
import type { T } from "../../src/locale/locale";
import { fixedAiId } from "../../src/ai/fixedAiPages";

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(async (name: string, args?: Record<string, unknown>) =>
    name === "forget_notes" ? args?.ids : undefined,
  ),
}));

const { command } = await import("../../src/platform/native");
const { Notebook } = await import("../../src/notebook/notebook");
const {
  emptyTrash,
  erasePage,
  firstLetter,
  movePage,
  pick,
  restorePage,
  trashedRoots,
} = await import("../../src/workspace/commands");

const t = ((key: string) =>
  key === "movedTo" ? "Moved to {place}" : key) as T;
const confirm = vi.fn(async () => "yes");
const decline = vi.fn(async () => null);

function page(id: string, overrides: Partial<Page> = {}): Page {
  return {
    id,
    title: id,
    kind: "page",
    parent: null,
    order: 1,
    icon: "",
    favorite: false,
    archived: null,
    updated: 0,
    cover: "",
    wide: false,
    ...overrides,
  };
}

function fakeBook(pages: Page[]) {
  return {
    pages: new Map(pages.map((item) => [item.id, item])),
    change: vi.fn(async () => {}),
    trashBranch: vi.fn(async () => {}),
    branch: vi.fn((id: string) => [id]),
    erase: vi.fn(async () => {}),
  };
}

function asBook(book: ReturnType<typeof fakeBook>) {
  return book as unknown as Book;
}

function ids(pages: Page[]) {
  return pages.map((item) => item.id);
}

function forgotten() {
  return vi
    .mocked(command)
    .mock.calls.filter(([name]) => name === "forget_notes")
    .flatMap(([, args]) => (args?.ids as string[]).map(String));
}

async function notebookWithTrash() {
  const book = await Notebook.create("Notizbuch");
  const kept = book.add("bleibt");
  const folder = book.add("Ordner");
  const child = book.add("Kind", "page", folder.id);
  const outer = book.add("Außen");
  const earlier = book.add("vorher gelöscht", "page", outer.id);

  await book.flush();
  await book.trashBranch(earlier.id, 1);
  await book.trashBranch(outer.id, 2);
  await book.trashBranch(folder.id, 3);

  return {
    book,
    kept: kept.id,
    trashed: [folder.id, child.id, outer.id, earlier.id],
    outer: outer.id,
    earlier: earlier.id,
  };
}

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe("workspace helpers", () => {
  it("takes the first visible character of a name in upper case", () => {
    expect(firstLetter("  élan")).toBe("É");
    expect(firstLetter("🧭 Kompass")).toBe("🧭");
    expect(firstLetter("   ")).toBe("K");
  });

  it("picks within the list even at the edges of the random range", () => {
    vi.spyOn(Math, "random").mockReturnValue(0.999999);
    expect(pick(["a", "b", "c"])).toBe("c");
    vi.spyOn(Math, "random").mockReturnValue(0);
    expect(pick(["a", "b", "c"])).toBe("a");
  });
});

describe("restoring from the trash", () => {
  it("moves a page to the top level when its parent is still in the trash", async () => {
    const book = fakeBook([
      page("parent", { archived: 1 }),
      page("child", { parent: "parent", archived: 1 }),
    ]);

    await restorePage(asBook(book), "child");
    expect(book.change).toHaveBeenCalledWith("child", { parent: null });
    expect(book.trashBranch).toHaveBeenCalledWith("child", null);
  });

  it("keeps a database row inside its trashed database", async () => {
    const book = fakeBook([
      page("db", { kind: "database", archived: 1 }),
      page("row", { kind: "row", parent: "db", archived: 1 }),
    ]);

    await restorePage(asBook(book), "row");
    expect(book.change).not.toHaveBeenCalled();
    expect(book.trashBranch).toHaveBeenCalledWith("row", null);
  });

  it("does nothing for an unknown page", async () => {
    const book = fakeBook([]);

    await restorePage(asBook(book), "missing");
    expect(book.trashBranch).not.toHaveBeenCalled();
  });
});

describe("moving pages", () => {
  it("names the new place and undoes to the old parent and order", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(5000);
    const moved = page("moved", { parent: "old", order: 7 });
    const book = fakeBook([moved, page("target", { title: "" })]);
    const toast = (await movePage(asBook(book), t, moved, "target"))!;

    expect(book.change).toHaveBeenCalledWith("moved", {
      parent: "target",
      order: 5000,
    });
    expect(toast.text).toBe("Moved to untitled");
    toast.undo!();
    expect(book.change).toHaveBeenLastCalledWith("moved", {
      parent: "old",
      order: 7,
    });
  });

  it("names the top level when moved out of every parent", async () => {
    const moved = page("moved", { parent: "old" });
    const toast = (await movePage(asBook(fakeBook([moved])), t, moved, null))!;

    expect(toast.text).toBe("Moved to root");
  });
});

describe("erasing", () => {
  it("erases nothing when the question is declined", async () => {
    const book = fakeBook([page("a")]);

    await erasePage(asBook(book), decline, t, page("a"));
    expect(decline).toHaveBeenCalledWith("eraseQuestion", undefined, {
      detail: "eraseDetail",
      action: "erase",
      danger: true,
    });
    expect(book.erase).not.toHaveBeenCalled();
  });

  it("erases a page with what was trashed along with it but not what was trashed before", async () => {
    const { book, outer, earlier } = await notebookWithTrash();

    await erasePage(book, confirm, t, book.pages.get(outer)!);
    expect(book.pages.has(outer)).toBe(false);
    expect(book.pages.get(earlier)?.archived).toBe(1);
    expect(book.pages.get(earlier)?.parent).toBeNull();
    expect(forgotten()).toEqual([outer]);
  });
});

describe("listing the trash", () => {
  it("lists a branch trashed in one go only by its top page", () => {
    const book = fakeBook([
      page("folder", { archived: 1 }),
      page("child", { parent: "folder", archived: 1 }),
      page("grandchild", { parent: "child", archived: 1 }),
      page("listed"),
    ]);

    expect(ids(trashedRoots(asBook(book)))).toEqual(["folder"]);
  });

  it("lists a page on its own when its parent was trashed at another time, is in use or is gone", () => {
    const book = fakeBook([
      page("folder", { archived: 2 }),
      page("earlier", { parent: "folder", archived: 1 }),
      page("inUse"),
      page("leftBehind", { parent: "inUse", archived: 3 }),
      page("orphan", { parent: "gone", archived: 4 }),
    ]);

    expect(ids(trashedRoots(asBook(book)))).toEqual([
      "folder",
      "earlier",
      "leftBehind",
      "orphan",
    ]);
  });

  it("is empty when nothing is trashed", () => {
    const book = fakeBook([page("a"), page("b", { parent: "a" })]);

    expect(trashedRoots(asBook(book))).toEqual([]);
  });
});

describe("emptying the trash", () => {
  it("erases nothing when the question is declined", async () => {
    const { book, trashed } = await notebookWithTrash();

    await emptyTrash(book, decline, t);
    expect(decline).toHaveBeenCalledWith("emptyTrashQuestion", undefined, {
      detail: "emptyTrashDetail",
      action: "emptyTrash",
      danger: true,
    });
    expect(trashed.every((id) => book.pages.has(id))).toBe(true);
    expect(forgotten()).toEqual([]);
  });

  it("erases every trashed page and keeps the pages in use", async () => {
    const { book, kept, trashed } = await notebookWithTrash();

    await emptyTrash(book, confirm, t);
    expect(ids([...book.pages.values()])).toEqual([kept]);
    expect(book.pages.get(kept)?.archived).toBeNull();
    expect(forgotten().sort()).toEqual([...trashed].sort());
    expect(trashedRoots(book)).toEqual([]);
  });

  it("keeps a trashed fixed AI page but erases the pages under it", async () => {
    const book = await Notebook.create("Notizbuch");
    const memory = fixedAiId(book.id, "memory")!;

    book.add("Erinnerungen", "page", null, memory);
    const note = book.add("Notiz", "page", memory);

    await book.flush();
    await book.trashBranch(memory, 1);
    await emptyTrash(book, confirm, t);
    expect(book.pages.has(memory)).toBe(true);
    expect(book.pages.has(note.id)).toBe(false);
    expect(forgotten()).toEqual([note.id]);
  });

  it("also erases trashed pages that were still loading when asked", async () => {
    const { book } = await notebookWithTrash();
    const late = page("late", { archived: 4 });

    vi.spyOn(book.pages, "whole").mockImplementationOnce(async () =>
      book.pages.set(late.id, late),
    );
    await emptyTrash(book, confirm, t);
    expect(book.pages.has(late.id)).toBe(false);
    expect(forgotten()).toContain(late.id);
  });

  it("leaves the pages in use alone when the trash is already empty", async () => {
    const book = await Notebook.create("Notizbuch");
    const kept = book.add("bleibt");

    await book.flush();
    await emptyTrash(book, confirm, t);
    expect(book.pages.has(kept.id)).toBe(true);
    expect(forgotten()).toEqual([]);
  });
});
