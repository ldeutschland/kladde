import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import type { Entry } from "../../src/notebook/notebook";
import type { DatabaseState } from "../../src/databaseView/useDatabaseState";

vi.mock("../../src/platform/native", () => ({ command: vi.fn() }));

const { addView, views } = await import("../../src/database/fields");
const { openDatabase } = await import("../../src/databaseView/databaseScope");

function shownView(visible: string[] | null) {
  const doc = new Y.Doc();
  const db: Entry = { id: "db", doc, rev: 0, kind: "database" };
  const view = { ...addView(db, "Tabelle", "table"), visible };

  views(db).set(view.id, view);
  const state = {
    db,
    schema: [],
    result: [],
    tabs: [view],
    heights: { heightsFor: () => new Map() },
    selection: { chosen: new Set() },
    offset: 0,
  } as unknown as DatabaseState;

  openDatabase(state, view).showField("neu");

  return views(db).get(view.id)?.visible;
}

describe("a new property", () => {
  it("is shown at the end of a view with hidden or moved columns", () => {
    expect(shownView(["b", "a"])).toEqual(["b", "a", "neu"]);
    expect(shownView([])).toEqual(["neu"]);
  });

  it("leaves a view alone that shows every column", () => {
    expect(shownView(null)).toBeNull();
  });
});
