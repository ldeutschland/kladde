import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import type { Entry } from "../../src/notebook/notebook";
import type { Automation } from "../../src/database/rules";

const native = vi.hoisted(() => ({
  notes: new Map<
    string,
    { id: string; parent: string; title: string; props: string }
  >(),
}));

vi.mock("../../src/workspace/TitleField", () => ({ selectTitle: vi.fn() }));
vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown>) => {
    if (name === "load_state") return new ArrayBuffer(0);
    const inside = [...native.notes.values()].filter(
      (note) => note.parent === args?.parent,
    );

    if (name === "rows")
      return [inside.map((n) => [n.id, n.title, n.props]), null, 1];
    if (name === "rows_changed")
      return [inside.map((n) => [n.id, n.title, n.props, false]), null, 1];
    if (name === "save")
      for (const note of args.notes as never[])
        native.notes.set((note as { id: string }).id, note);

    return undefined;
  }),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { copyPages } = await import("../../src/notebook/copyPages");
const { restoreContent } = await import("../../src/notebook/content");
const { fields, newField } = await import("../../src/database/fields");
const { automations, localDate } = await import("../../src/database/rules");
const { renameOption } = await import("../../src/database/rowEntries");
const { duplicateRow, runRule } =
  await import("../../src/databaseView/rowEdits");
const { duplicatePage } = await import("../../src/workspace/pageActions");

const OLD_DAY = "2020-01-15";

const valuesOf = (entry: Entry) =>
  Object.values(entry.doc.getMap("properties").toJSON());

function addRule(database: Entry, extra: Partial<Automation>) {
  automations(database).set("rule", {
    id: "rule",
    name: "rule",
    enabled: true,
    trigger: "change",
    watch: "",
    filters: [],
    match: "all",
    value: "",
    ...extra,
  } as Automation);
}

async function stampedRow() {
  const book = await Notebook.create("Test");
  const database = book.add("Aufgaben", "database");
  const status = newField(database, "Status", "status", ["Offen", "Fertig"]);
  const day = newField(database, "Fertig am", "date");
  const row = book.add("Zeile", "row", database.id);

  row.doc.getMap("properties").set(status, "Fertig");
  row.doc.getMap("properties").set(day, OLD_DAY);
  await book.flush();
  addRule(database, {
    watch: status,
    field: day,
    action: "stamp",
    actions: [{ field: day, action: "stamp", value: "" }],
  });
  await book.flush();

  return { book, database, status, day, row };
}

describe("writes that are no edits", () => {
  it("does not stamp a duplicated row", async () => {
    const { book, database, row } = await stampedRow();

    await duplicateRow({ book, db: database, setRows: () => {} }, row.id);
    const copy = [...book.pages.values()].find(
      (page) => page.kind === "row" && page.id !== row.id,
    )!;

    expect(valuesOf(await book.load(copy.id))).toEqual(["Fertig", OLD_DAY]);
  });

  it.each([
    ["copied", false],
    ["moved", true],
  ])("does not stamp the rows of a %s database", async (_, move) => {
    const { book, database } = await stampedRow();
    const target = await Notebook.create("Ziel");
    const id = await copyPages(book, target, database.id, move);
    const row = [...target.pages.values()].find((page) => page.parent === id)!;

    expect(valuesOf(await target.load(row.id))).toEqual(["Fertig", OLD_DAY]);
  });

  it("does not treat a duplicated row as a new one", async () => {
    const { book, database, row } = await stampedRow();
    const priority = newField(database, "Priorität", "text");

    addRule(database, {
      trigger: "create",
      actions: [{ field: priority, action: "set", value: "neu" }],
    });
    const copy = await copyPages(book, book, row.id, false);

    await book.flush();

    expect(valuesOf(await book.load(copy))).toEqual(["Fertig", OLD_DAY]);
  });

  it("does not stamp rows whose option is renamed", async () => {
    const { book, database, status, row } = await stampedRow();
    const field = fields(database).get(status)!;

    fields(database).set(status, { ...field, options: ["Offen", "Erledigt"] });
    await renameOption(book, database, status, "Fertig", "Erledigt");
    await book.flush();

    expect(valuesOf(row)).toEqual(["Erledigt", OLD_DAY]);
  });

  it("does not stamp a row restored from an earlier version", async () => {
    const { book, status, row } = await stampedRow();
    const saved = new Y.Doc();

    Y.applyUpdate(saved, Y.encodeStateAsUpdate(row.doc));
    row.doc.getMap("properties").set(status, "Offen");
    await book.flush();
    restoreContent(row, { ...row, doc: saved });
    await book.flush();

    expect(valuesOf(row)).toEqual(["Fertig", OLD_DAY]);
  });

  it("still stamps an edit", async () => {
    const { book, status, day, row } = await stampedRow();

    row.doc.getMap("properties").set(status, "Offen");
    await book.flush();

    expect(row.doc.getMap("properties").get(day)).not.toBe(OLD_DAY);
  });
});

describe("a row duplicated from its page menu", () => {
  it("gets an automatic ID of its own and opens", async () => {
    const book = await Notebook.create("Test");
    const database = book.add("Aufgaben", "database");
    const number = newField(database, "Nr.", "autoId");
    const row = book.add("Zeile", "row", database.id);

    await book.flush();
    const open = vi.fn(async () => {});

    await duplicatePage(
      { book, open, overlays: { setPopup: () => {} } } as never,
      row.id,
    );
    const copy = [...book.pages.values()].find(
      (page) => page.kind === "row" && page.id !== row.id,
    )!;
    const idOf = async (id: string) =>
      (await book.load(id)).doc.getMap("properties").get(number);

    expect(open).toHaveBeenCalledWith(copy.id);
    expect(await idOf(row.id)).toBe("1");
    expect(await idOf(copy.id)).toBe("2");
  });
});

describe("the created and edited dates", () => {
  it.each(["created", "edited"] as const)(
    "reach an automation as %s",
    async (type) => {
      const book = await Notebook.create("Test");
      const database = book.add("Aufgaben", "database");
      const time = newField(database, "Zeit", type);
      const day = newField(database, "Tag", "date");

      addRule(database, {
        trigger: "create",
        filters: [{ field: time, op: "filledValue", value: "" }],
        actions: [{ field: day, action: "copy", value: time }],
      });
      await book.flush();
      const row = book.add("Zeile", "row", database.id);

      await book.flush();

      expect(row.doc.getMap("properties").get(day)).toBe(localDate());
    },
  );
});

describe("values of linked databases", () => {
  async function linkedRow(trigger: string) {
    const book = await Notebook.create("Test");
    const tasks = book.add("Aufgaben", "database");
    const hours = newField(tasks, "Stunden", "number");
    const task = book.add("Aufgabe", "row", tasks.id);

    task.doc.getMap("properties").set(hours, "7");
    const projects = book.add("Projekte", "database");
    const link = newField(projects, "Aufgaben", "relation", [], tasks.id);

    newField(projects, "Summe", "rollup", [], undefined, {
      relation: link,
      property: hours,
      rollup: "sum",
    });
    const invoice = newField(projects, "Rechnung", "number");
    const row = book.add("Projekt", "row", projects.id);
    const step = { field: invoice, action: "formula" as const };
    const value = 'prop("Summe") * 100';

    addRule(projects, {
      trigger,
      ...step,
      actions: [{ ...step, value }],
    } as Partial<Automation>);
    await book.flush();
    row.doc.getMap("properties").set(link, task.id);
    await book.flush();

    return { book, projects, row, invoice };
  }

  it("reach an automation that runs on a change", async () => {
    const { row, invoice } = await linkedRow("change");

    expect(row.doc.getMap("properties").get(invoice)).toBe("700");
  });

  it("reach a button", async () => {
    const { book, projects, row, invoice } = await linkedRow("manual");
    const button = { ...fields(projects).get(invoice)!, rule: "rule" };

    await runRule(book, projects, row, "Projekt", button);

    expect(row.doc.getMap("properties").get(invoice)).toBe("700");
  });
});
