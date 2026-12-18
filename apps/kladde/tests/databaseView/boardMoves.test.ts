import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import {
  cardMove,
  moveCard,
  type BoardMoves,
} from "../../src/databaseView/boardMoves";
import { arrangeRows } from "../../src/databaseView/arrange";
import { fields, views } from "../../src/database/fields";
import { rowOrder } from "../../src/database/rowOrder";
import {
  MANUAL_ORDER,
  type Field,
  type Row,
  type View,
} from "../../src/database/types";
import type { T } from "../../src/locale/locale";
import type { Entry, Notebook } from "../../src/notebook/notebook";

const t = ((key: string) => key) as T;
const STATE: Field = {
  id: "state",
  name: "state",
  type: "status",
  options: ["todo", "doing", "done"],
};
const baseView: View = {
  id: "v",
  name: "v",
  type: "board",
  filters: [],
  match: "all",
  sort: "",
  descending: false,
  group: "",
  visible: null,
  widths: {},
};
const SORTED: Partial<View> = { sort: "state", descending: true };

function row(id: string, state: string): Row {
  return { id, title: id, values: { state } };
}

function board(view: Partial<View> = {}, answer: string | null = "ok") {
  const db: Entry = { id: "db", doc: new Y.Doc(), rev: 0, kind: "database" };
  const active = { ...baseView, ...view };
  const result = [row("a", "todo"), row("b", "todo"), row("c", "doing")];
  const entries = new Map(
    result.map((r): [string, Entry] => [
      r.id,
      { id: r.id, doc: new Y.Doc(), rev: 0, kind: "row" },
    ]),
  );
  const book = {
    pages: new Map(result.map((r) => [r.id, { id: r.id, parent: db.id }])),
    load: async (id: string) => entries.get(id),
  };
  const ask = vi.fn(async () => answer);
  const moves: BoardMoves = {
    store: { book: book as unknown as Notebook, db, setRows: vi.fn() },
    active,
    result,
    groupField: STATE,
    ask,
    t,
  };

  fields(db).set(STATE.id, STATE);
  views(db).set(active.id, active);

  return {
    moves,
    ask,
    arranged: arrangeRows(db, active, [STATE], result, false),
    order: () => rowOrder(db).toArray(),
    sort: () => views(db).get(active.id)?.sort,
    state: (id: string) =>
      entries.get(id)?.doc.getMap<string>("properties").get("state"),
  };
}

describe("where a card lands", () => {
  it("gives no move for a drop where the card already was", () => {
    const { arranged } = board();

    expect(cardMove(arranged, "a", "todo", "todo", 0)).toBeNull();
    expect(cardMove(arranged, "b", "todo", "todo", 1)).toBeNull();
  });

  it("places the card between its new neighbours, not counting itself", () => {
    const { arranged } = board();

    expect(cardMove(arranged, "a", "todo", "todo", 1)).toEqual({
      id: "a",
      column: "todo",
      within: true,
      place: { before: null, after: "b" },
    });
    expect(cardMove(arranged, "c", "doing", "todo", 1)?.place).toEqual({
      before: "b",
      after: "a",
    });
    expect(cardMove(arranged, "c", "doing", "done", 0)?.place).toEqual({
      before: null,
      after: null,
    });
  });
});

describe("moving cards", () => {
  it("switches an unsorted board to its shown order and places the card there", async () => {
    const { moves, ask, arranged, order, sort, state } = board();
    const move = cardMove(arranged, "c", "doing", "todo", 1);

    await moveCard(moves, move!);

    expect(state("c")).toBe("todo");
    expect(sort()).toBe(MANUAL_ORDER);
    expect(order()).toEqual(["a", "c", "b"]);
    expect(ask).not.toHaveBeenCalled();
  });

  it("asks before reordering a sorted board and leaves it alone when declined", async () => {
    const declined = board(SORTED, null);
    const confirmed = board(SORTED, "ok");
    const move = cardMove(declined.arranged, "a", "todo", "todo", 1)!;

    await moveCard(declined.moves, move);
    await moveCard(confirmed.moves, move);

    expect(declined.ask).toHaveBeenCalledWith(
      "arrangeManuallyQuestion",
      undefined,
      expect.objectContaining({ action: "arrangeManually" }),
    );
    expect(declined.sort()).toBe("state");
    expect(declined.order()).toEqual([]);
    expect(confirmed.sort()).toBe(MANUAL_ORDER);
    expect(confirmed.order()).toEqual(["b", "a", "c"]);
  });

  it("moves a card into another column of a sorted board without asking or reordering", async () => {
    const { moves, ask, arranged, order, sort, state } = board(SORTED);

    await moveCard(moves, cardMove(arranged, "c", "doing", "todo", 0)!);

    expect(state("c")).toBe("todo");
    expect(sort()).toBe("state");
    expect(order()).toEqual([]);
    expect(ask).not.toHaveBeenCalled();
  });

  it("stops when the new column is not an option of the property", async () => {
    const { moves, arranged, order, sort, state } = board();

    await moveCard(moves, cardMove(arranged, "c", "doing", "<b>x</b>", 0)!);

    expect(state("c")).toBeUndefined();
    expect(sort()).toBe("");
    expect(order()).toEqual([]);
  });
});
