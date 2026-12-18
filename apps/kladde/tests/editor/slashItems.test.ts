import { afterEach, describe, expect, it, vi } from "vitest";
import { BlockNoteEditor } from "@blocknote/core";
import type { Entry, Notebook } from "../../src/notebook/notebook";
import type { T } from "../../src/locale/locale";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async () => undefined),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { schema } = await import("../../src/editor/schema");
const { slashItems } = await import("../../src/editor/slashItems");

type Item = ReturnType<typeof slashItems>[number];

const t = ((key: string) => key) as T;
const PARENT = "parent";
const CHILD = "11111111-2222-4333-8444-555555555555";
const TODAY = new Date(2026, 11, 17, 10);
const GROUPS = [
  "ai",
  "slashText",
  "slashHeadings",
  "slashLists",
  "callouts",
  "slashInsert",
  "slashMedia",
  "pages",
];

interface Offered {
  record?: boolean;
  inline?: boolean;
}

function editorWithText() {
  const editor = BlockNoteEditor.create({
    schema,
    initialContent: [{ id: "a", type: "paragraph", content: "Notiz" }],
  });

  editor.setTextCursorPosition("a", "end");

  return editor as unknown as BlockNoteEditor;
}

function menu(offered: Offered = {}, query = "") {
  const editor = editorWithText();
  const book = { add: vi.fn(() => ({ id: CHILD })) };
  const open = vi.fn();
  const items = slashItems(
    {
      editor,
      book: book as unknown as Notebook,
      entry: { id: PARENT } as Entry,
      t,
      open,
      record: offered.record ? vi.fn() : undefined,
      startInline: offered.inline ? vi.fn() : undefined,
    },
    query,
  );

  return { editor, book, open, items };
}

function everything(query = "") {
  return menu({ record: true, inline: true }, query).items;
}

function titlesFor(query: string) {
  return everything(query).map((item) => item.title);
}

function groupRuns(items: Item[]) {
  const groups = items.map((item) => item.group);

  return groups.filter((group, index) => group !== groups[index - 1]);
}

function titlesIn(items: Item[], group: string) {
  return items.filter((item) => item.group === group).map((item) => item.title);
}

function chosen(items: Item[], title: string) {
  const item = items.find((entry) => entry.title === title);

  if (!item) throw Error("No entry " + title);
  item.onItemClick();
}

function inlineContent(editor: BlockNoteEditor) {
  return editor.document[0].content;
}

afterEach(() => {
  vi.useRealTimers();
});

describe("the / menu", () => {
  it("sorts the entries into one run per group in a fixed order", () => {
    const items = everything();

    expect(groupRuns(items)).toEqual(GROUPS);
    expect(titlesIn(items, "slashText")).toEqual([
      "Paragraph",
      "Quote",
      "Divider",
    ]);
    expect(titlesIn(items, "callouts")).toEqual([
      "calloutNote",
      "calloutTip",
      "calloutImportant",
      "calloutWarning",
      "calloutCaution",
    ]);
    expect(titlesIn(items, "slashInsert").at(-1)).toBe("date");
    expect(titlesIn(items, "pages")).toEqual(["link", "child", "newDb"]);
  });

  it("leaves out the assistant and the audio note when they are not offered", () => {
    const { items } = menu();

    expect(groupRuns(items)).toEqual(GROUPS.slice(1));
    expect(titlesIn(items, "slashMedia")).toEqual([
      "Image",
      "Video",
      "Audio",
      "File",
    ]);
  });

  it("finds entries by the German and English words added to them", () => {
    expect(titlesFor("todo")).toEqual(["Check List"]);
    expect(titlesFor("zitat")).toEqual(["Quote"]);
    expect(titlesFor("klappliste")).toEqual(["Toggle List"]);
    expect(titlesFor("warnung")).toEqual(["calloutWarning"]);
    expect(titlesFor("heute")).toEqual(["date"]);
    expect(titlesFor("diktat")).toEqual(["audioNote"]);
    expect(titlesFor("seitenlink")).toEqual(["link"]);
    expect(titlesFor("datenbank")).toEqual(["newDb"]);
  });

  it("shows shortcuts as key signs without dashes", () => {
    const badges = new Map(
      everything().map((item) => [item.title, item.badge]),
    );

    expect(badges.get("Heading 1")).toMatch(/^(⌘|Ctrl)⌥1$/);
    expect(badges.get("Bullet List")).toMatch(/^(⌘|Ctrl)⇧8$/);
    expect(badges.get("Code Block")).toMatch(/^(⌘|Ctrl)⌥C$/);
    expect([...badges.values()].some((badge) => badge?.includes("-"))).toBe(
      false,
    );
  });

  it("puts a chip for today at the cursor", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(TODAY);
    const { editor, items } = menu();

    chosen(items, "date");

    expect(inlineContent(editor)).toContainEqual({
      type: "pageLink",
      props: { page: "2026-12-17" },
    });
  });

  it("creates a subpage or a database under the page, links and opens it", () => {
    const page = menu();
    const database = menu();

    chosen(page.items, "child");
    chosen(database.items, "newDb");

    expect(page.book.add).toHaveBeenCalledWith("", "page", PARENT);
    expect(database.book.add).toHaveBeenCalledWith("newDb", "database", PARENT);
    expect(page.open).toHaveBeenCalledWith(CHILD);
    expect(inlineContent(page.editor)).toContainEqual({
      type: "pageLink",
      props: { page: CHILD },
    });
  });
});
