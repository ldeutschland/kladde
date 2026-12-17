import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import {
  orderLike,
  orderVersion,
  placeRow,
  rowOrder,
  type Placement,
} from "../../src/database/rowOrder";
import type { Entry } from "../../src/notebook/notebook";

const NOWHERE: Placement = { before: null, after: null };

function database(order: unknown[] = []) {
  const db: Entry = { id: "db", doc: new Y.Doc(), rev: 0, kind: "database" };

  rowOrder(db).push(order as string[]);

  return db;
}

function order(db: Entry) {
  return rowOrder(db).toArray();
}

function updatesWhile(db: Entry, change: () => void) {
  let updates = 0;
  const count = () => updates++;

  db.doc.on("update", count);
  change();
  db.doc.off("update", count);

  return updates;
}

describe("placing a row", () => {
  it("puts the row before a neighbour, or after one, or at the end", () => {
    const db = database(["a", "b", "c", "d"]);
    const shown = order(db);

    placeRow(db, "d", { before: "b", after: "a" }, shown);
    expect(order(db)).toEqual(["a", "d", "b", "c"]);

    placeRow(db, "a", { before: "gone", after: "c" }, shown);
    expect(order(db)).toEqual(["d", "b", "c", "a"]);

    placeRow(db, "d", NOWHERE, shown);
    expect(order(db)).toEqual(["b", "c", "a", "d"]);
  });

  it("adds shown rows the order does not know yet before placing", () => {
    const db = database(["b"]);

    placeRow(db, "c", { before: "b", after: null }, ["a", "b", "c"]);

    expect(order(db)).toEqual(["c", "b", "a"]);
  });

  it("drops every copy of the row and never places it next to itself", () => {
    const db = database(["a", "b", "a", "c"]);

    placeRow(db, "a", { before: "a", after: "c" }, []);

    expect(order(db)).toEqual(["b", "c", "a"]);
  });

  it("changes the order in a single update", () => {
    const db = database(["a", "b", "c"]);

    expect(
      updatesWhile(db, () =>
        placeRow(db, "c", { before: "a", after: null }, ["a", "b", "c", "d"]),
      ),
    ).toBe(1);
  });
});

describe("taking over a shown order", () => {
  it("puts the shown rows first and keeps the others after them", () => {
    const db = database(["x", "b", 7, "a", "y", "x"]);

    orderLike(db, ["a", "b", "a"]);

    expect(order(db)).toEqual(["a", "b", "x", "y"]);
  });

  it("counts each change of the order", () => {
    const db = database(["a", "b"]);
    const list = rowOrder(db);

    expect(orderVersion(list)).toBe(0);
    placeRow(db, "a", NOWHERE, []);
    orderLike(db, ["b", "a"]);

    expect(orderVersion(list)).toBe(2);
  });
});
