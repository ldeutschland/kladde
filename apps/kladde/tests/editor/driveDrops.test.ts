import { describe, expect, it } from "vitest";
import type { BlockNoteEditor } from "@blocknote/core";
import {
  MAX_DROPPED_LINKS,
  insertDriveLinks,
} from "../../src/editor/driveDrops";

function recordingEditor() {
  const calls: { content: unknown; reference: string; place: string }[] = [];
  const editor = {
    insertBlocks: (
      blocks: { content: unknown }[],
      reference: string,
      place: string,
    ) => {
      calls.push({ content: blocks[0].content, reference, place });

      return [{ id: "block" + calls.length }];
    },
  };

  return { editor: editor as unknown as BlockNoteEditor, calls };
}

describe("dropping Drive items into a page", () => {
  it("insert one linked paragraph per item in drag order", () => {
    const { editor, calls } = recordingEditor();
    const last = insertDriveLinks(editor, ["a", "b"], "start", "before");

    expect(calls).toEqual([
      {
        content: [{ type: "pageLink", props: { page: "a" } }],
        reference: "start",
        place: "before",
      },
      {
        content: [{ type: "pageLink", props: { page: "b" } }],
        reference: "block1",
        place: "after",
      },
    ]);
    expect(last).toBe("block2");
  });

  it("stop at the drop limit and do nothing without items", () => {
    const { editor, calls } = recordingEditor();
    const ids = Array.from(
      { length: MAX_DROPPED_LINKS + 5 },
      (_, n) => "i" + n,
    );

    insertDriveLinks(editor, ids, "start", "after");
    expect(calls).toHaveLength(MAX_DROPPED_LINKS);
    expect(insertDriveLinks(editor, [], "start", "after")).toBeNull();
  });
});
