import { describe, expect, it, vi } from "vitest";
import type { Notebook, Page } from "../../src/notebook/notebook";
import { translator, type T } from "../../src/locale/locale";
import type { PageMenuActions } from "../../src/workspace/PageMenu";
import { fixedAiId } from "../../src/ai/fixedAiPages";
import {
  addMenuEntries,
  pageMenuEntries,
  shownItems,
  type MenuEntry,
} from "../../src/workspace/nativeMenus";

const NOTEBOOK = "1234abcd-5678-4abc-9def-0123456789ab";
const MAX_MENU_ITEMS = 24;
const MAX_MENU_TEXT = 80;
const MAX_GROUP = 9;
const MENU_ID = /^[A-Za-z]{1,32}$/;
const SYMBOL = /^[a-z0-9.]{1,64}$/;
const PLAIN_TEXT = /^\P{Cc}*$/u;
const NATIVE_FIELDS = [
  "id",
  "title",
  "symbol",
  "group",
  "checked",
  "destructive",
  "disabled",
  "subtitle",
];
const t = ((key: string) => key) as T;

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

function actions(): PageMenuActions {
  return {
    openTab: vi.fn(),
    duplicate: vi.fn(),
    chooseRole: vi.fn(),
    rename: vi.fn(),
    move: vi.fn(),
    create: vi.fn(),
    record: vi.fn(),
    history: vi.fn(),
    find: vi.fn(),
    export: vi.fn(),
    trash: vi.fn(),
  };
}

function menuFor(target: Page, others: Page[] = [], aiOn = true) {
  const book = {
    id: NOTEBOOK,
    pages: new Map([target, ...others].map((item) => [item.id, item])),
    settings: new Map<string, unknown>(),
    change: vi.fn(async () => {}),
  };
  const handlers = actions();
  const entries = pageMenuEntries({
    book: book as unknown as Notebook,
    page: target,
    t,
    aiOn,
    actions: handlers,
    chooseRole: vi.fn(),
  });

  return { book, handlers, entries };
}

function ids(entries: MenuEntry[]) {
  return entries.map((item) => item.id);
}

function find(entries: MenuEntry[], id: string) {
  return entries.find((item) => item.id === id);
}

describe("native page menu", () => {
  it("offers moving, AI roles and the trash for an ordinary page", () => {
    const target = page("a");
    const { handlers, entries } = menuFor(target);

    expect(ids(entries)).toEqual([
      "small",
      "duplicate",
      "move",
      "child",
      "childDatabase",
      "record",
      "role",
      "exclude",
      "find",
      "history",
      "share",
      "trash",
    ]);
    expect(find(entries, "trash")?.destructive).toBe(true);
    find(entries, "trash")!.run();
    expect(handlers.trash).toHaveBeenCalledWith(target);
  });

  it("offers no way to trash, move or reassign a fixed AI page", () => {
    const memory = page(fixedAiId(NOTEBOOK, "memory")!);
    const { entries } = menuFor(memory);

    expect(ids(entries)).not.toContain("trash");
    expect(ids(entries)).not.toContain("move");
    expect(ids(entries)).not.toContain("role");
    expect(ids(entries)).toContain("exclude");
  });

  it("keeps database rows in place and databases out of page-only actions", () => {
    const row = menuFor(page("row", { kind: "row", parent: "db" }));
    const database = menuFor(page("db", { kind: "database" }));

    expect(ids(row.entries)).not.toContain("move");
    expect(ids(row.entries)).not.toContain("child");
    expect(ids(database.entries)).not.toContain("find");
    expect(ids(database.entries)).not.toContain("record");
    expect(ids(database.entries)).not.toContain("role");
    expect(ids(database.entries)).toContain("exclude");
  });

  it("shows no AI entries while AI is off", () => {
    const { entries } = menuFor(page("a"), [], false);

    expect(ids(entries)).not.toContain("role");
    expect(ids(entries)).not.toContain("exclude");
  });

  it("shows an exclusion inherited from a parent as checked but not switchable", () => {
    const parent = page("parent", { aiExcluded: true });
    const child = page("child", { parent: "parent" });
    const inherited = find(menuFor(child, [parent]).entries, "exclude");
    const own = find(menuFor(parent).entries, "exclude");

    expect(inherited).toMatchObject({ checked: true, disabled: true });
    expect(own).toMatchObject({ checked: true, disabled: false });
  });

  it("switches the page's own exclusion from AI", () => {
    const target = page("a");
    const { book, entries } = menuFor(target);

    find(entries, "exclude")!.run();
    expect(book.change).toHaveBeenCalledWith("a", { aiExcluded: true });
  });

  it("names the AI role of a page under its role", () => {
    const folder = page(fixedAiId(NOTEBOOK, "template")!);
    const target = page("a", { parent: folder.id });
    const { entries } = menuFor(target, [folder]);

    expect(find(entries, "role")?.subtitle).toBe("aiTemplates");
  });
});

function allMenus(translate: T) {
  const quick = {
    page: vi.fn(),
    database: vi.fn(),
    capture: vi.fn(),
    voice: vi.fn(),
    clipWeb: vi.fn(),
    photo: vi.fn(),
  };
  const targets = [
    page("a"),
    page("row", { kind: "row", parent: "db" }),
    page("db", { kind: "database" }),
    page(fixedAiId(NOTEBOOK, "root")!),
  ];
  const pageMenus = targets.map((target) =>
    pageMenuEntries({
      book: menuFor(target).book as unknown as Notebook,
      page: target,
      t: translate,
      aiOn: true,
      actions: actions(),
      chooseRole: vi.fn(),
    }),
  );

  return [addMenuEntries(translate, quick), ...pageMenus];
}

describe("native menu items", () => {
  it("sends only the fields the native side accepts", () => {
    const { entries } = menuFor(page("a"));

    for (const item of shownItems(entries))
      for (const key of Object.keys(item)) expect(NATIVE_FIELDS).toContain(key);
  });

  it("stay within what the native side accepts in every language", () => {
    for (const language of ["de", "en"])
      for (const menu of allMenus(translator(language))) {
        expect(menu.length).toBeLessThanOrEqual(MAX_MENU_ITEMS);

        for (const item of shownItems(menu)) {
          expect(item.id).toMatch(MENU_ID);
          expect(item.symbol).toMatch(SYMBOL);
          expect(item.group).toBeLessThanOrEqual(MAX_GROUP);
          expect(item.title).toMatch(PLAIN_TEXT);
          expect(Array.from(item.title).length).toBeLessThanOrEqual(
            MAX_MENU_TEXT,
          );
        }
      }
  });
});
