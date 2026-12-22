import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { renameOption, rowEntries } from "../../src/database/rowEntries";
import { addView, fields, views } from "../../src/database/fields";
import { automations } from "../../src/database/rules";
import type { Rule } from "../../src/database/types";
import type { Entry, Notebook, Page } from "../../src/notebook/notebook";

const db: Entry = { id: "db", doc: new Y.Doc(), rev: 0, kind: "database" };

function bookWith(pages: Partial<Page>[], values: Record<string, string>) {
  const entries = new Map<string, Entry>();
  let flushes = 0;

  for (const page of pages) {
    const entry: Entry = {
      id: page.id!,
      doc: new Y.Doc(),
      rev: 0,
      kind: "row",
    };

    if (values[page.id!] !== undefined)
      entry.doc.getMap("properties").set("tags", values[page.id!]);
    entries.set(page.id!, entry);
  }

  const book = {
    pages: new Map(pages.map((p) => [p.id!, p])),
    load: async (id: string) => entries.get(id)!,
    flush: async () => {
      flushes++;
    },
  };
  const tags = (id: string) =>
    entries.get(id)!.doc.getMap<string>("properties").get("tags");

  return { book: book as unknown as Notebook, tags, flushes: () => flushes };
}

const rowPage = (id: string, extra: Partial<Page> = {}): Partial<Page> => ({
  id,
  kind: "row",
  parent: "db",
  archived: null,
  ...extra,
});

describe("row entries", () => {
  it("loads only live rows of the database", async () => {
    const { book } = bookWith(
      [
        rowPage("a"),
        rowPage("trashed", { archived: 1 }),
        rowPage("foreign", { parent: "other" }),
        rowPage("child", { kind: "page" }),
      ],
      {},
    );

    expect((await rowEntries(book, db)).map((e) => e.id)).toEqual(["a"]);
  });
});

describe("renaming options", () => {
  it("renames the option in views and automations of the database", async () => {
    const { book } = bookWith([], {});
    const own: Entry = {
      id: "own",
      doc: new Y.Doc(),
      rev: 0,
      kind: "database",
    };
    const open: Rule = { field: "tags", op: "hasOption", value: "Open" };
    const title: Rule = { field: "name", op: "contains", value: "Open" };
    const view = addView(own, "Board", "board");

    views(own).set(view.id, {
      ...view,
      group: "tags",
      columns: ["Open", "Later"],
      filters: [open, title],
      groups: [{ filters: [open], match: "all" }],
      tints: [{ filters: [open], match: "all", color: 1 }],
    });
    automations(own).set("a", {
      id: "a",
      name: "a",
      enabled: true,
      trigger: "change",
      watch: "",
      filters: [open],
      match: "all",
      field: "tags",
      action: "set",
      value: "Open",
      actions: [
        { field: "tags", action: "addOption", value: "Open" },
        { field: "name", action: "append", value: "Open" },
      ],
    });
    await renameOption(book, own, "tags", "Open", "Doing");
    const renamed = { ...open, value: "Doing" };

    expect(views(own).get(view.id)).toMatchObject({
      columns: ["Doing", "Later"],
      filters: [renamed, title],
      groups: [{ filters: [renamed] }],
      tints: [{ filters: [renamed] }],
    });
    expect(automations(own).get("a")).toMatchObject({
      filters: [renamed],
      value: "Doing",
      actions: [
        { field: "tags", value: "Doing" },
        { field: "name", value: "Open" },
      ],
    });
  });

  it("renames the columns of a board that groups by the property on its own", async () => {
    const { book } = bookWith([], {});
    const doc = new Y.Doc();
    const own: Entry = { id: "own", doc, rev: 0, kind: "database" };

    for (const id of ["tags", "other"])
      fields(own).set(id, { id, name: id, type: "status", options: ["Open"] });
    const board = addView(own, "Board", "board");
    const elsewhere = addView(own, "Anderes", "board");

    views(own).set(board.id, { ...board, columns: ["Later", "Open"] });
    views(own).set(elsewhere.id, {
      ...elsewhere,
      group: "other",
      columns: ["Later", "Open"],
    });
    await renameOption(book, own, "tags", "Open", "Doing");

    expect(views(own).get(board.id)?.columns).toEqual(["Later", "Doing"]);
    expect(views(own).get(elsewhere.id)?.columns).toEqual(["Later", "Open"]);
  });

  it("renames exact entries in every row and flushes once", async () => {
    const { book, tags, flushes } = bookWith(
      [rowPage("a"), rowPage("b"), rowPage("c")],
      { a: "Open, Later", b: "Opened", c: "Later" },
    );

    await renameOption(book, db, "tags", "Open", "Doing");

    expect(tags("a")).toBe("Doing,Later");
    expect(tags("b")).toBe("Opened");
    expect(tags("c")).toBe("Later");
    expect(flushes()).toBe(1);
  });

  it("leaves rows without the option untouched", async () => {
    const { book, tags } = bookWith([rowPage("a"), rowPage("b")], {
      a: " Later ,  Soon",
    });

    await renameOption(book, db, "tags", "Open", "Doing");

    expect(tags("a")).toBe(" Later ,  Soon");
    expect(tags("b")).toBeUndefined();
  });

  it("does not touch trashed rows", async () => {
    const { book, tags } = bookWith([rowPage("a", { archived: 1 })], {
      a: "Open",
    });

    await renameOption(book, db, "tags", "Open", "Doing");

    expect(tags("a")).toBe("Open");
  });
});
