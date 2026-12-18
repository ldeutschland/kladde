import { describe, expect, it } from "vitest";
import {
  NOTHING,
  clickMode,
  clicked,
  everything,
  stillShown,
} from "../../src/drive/driveSelection";

const ORDER = ["a", "b", "c", "d", "e"];

describe("drive selection", () => {
  it("picks one item on a plain click", () => {
    expect(
      clicked({ ids: ["a", "b"], anchor: "a" }, ORDER, "c", "only"),
    ).toEqual({
      ids: ["c"],
      anchor: "c",
    });
  });

  it("adds and removes items with the command key", () => {
    const one = clicked(NOTHING, ORDER, "b", "toggle");
    const two = clicked(one, ORDER, "d", "toggle");

    expect(two.ids).toEqual(["b", "d"]);
    expect(clicked(two, ORDER, "b", "toggle").ids).toEqual(["d"]);
  });

  it("selects a range from the anchor in both directions", () => {
    const start = clicked(NOTHING, ORDER, "b", "only");

    expect(clicked(start, ORDER, "d", "range").ids).toEqual(["b", "c", "d"]);
    expect(clicked(start, ORDER, "a", "range").ids).toEqual(["a", "b"]);
  });

  it("grows a range from its first row when there was no anchor", () => {
    const first = clicked(NOTHING, ORDER, "c", "range");

    expect(first).toEqual({ ids: ["c"], anchor: "c" });
    expect(clicked(first, ORDER, "e", "range")).toEqual({
      ids: ["c", "d", "e"],
      anchor: "c",
    });

    const lost = stillShown({ ids: ["a", "b"], anchor: "a" }, ["b", "c"]);

    expect(lost.anchor).toBeNull();
    expect(clicked(lost, ["b", "c"], "b", "range").anchor).toBe("b");
  });

  it("selects everything and forgets what is no longer listed", () => {
    const all = everything(ORDER);

    expect(all.ids).toEqual(ORDER);
    expect(stillShown(all, ["a", "c"]).ids).toEqual(["a", "c"]);
    expect(stillShown({ ids: ["x"], anchor: "x" }, ORDER)).toEqual(NOTHING);
  });

  it("reads the click mode from the modifier keys", () => {
    expect(clickMode({ metaKey: false, ctrlKey: false, shiftKey: true })).toBe(
      "range",
    );
    expect(clickMode({ metaKey: true, ctrlKey: false, shiftKey: false })).toBe(
      "toggle",
    );
    expect(clickMode({ metaKey: false, ctrlKey: false, shiftKey: false })).toBe(
      "only",
    );
  });
});
