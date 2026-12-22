import { describe, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type { BlockNoteEditor } from "@blocknote/core";
import {
  useActiveEditor,
  type ActiveEditor,
} from "../../src/workspace/useActiveEditor";

const NOTE = [{ type: "paragraph" as const, content: "Aufnahme" }];

function recording(ids: string[], cursor: string) {
  const document = ids.map((id) => ({
    id,
    type: "paragraph",
    content: [{ type: "text", text: id }],
  }));
  const editor = {
    document,
    isFocused: () => true,
    getTextCursorPosition: () => ({
      block: document.find((block) => block.id === cursor),
    }),
    getBlock: (id: string) => document.find((block) => block.id === id),
    insertBlocks: vi.fn(),
    replaceBlocks: vi.fn(),
  };
  let active: ActiveEditor;

  function Page() {
    active = useActiveEditor();

    return null;
  }

  renderToStaticMarkup(createElement(Page));
  active!.register(editor as unknown as BlockNoteEditor);
  active!.markRecordingSpot();

  return { editor, document, insertNote: active!.insertNote };
}

describe("an audio note", () => {
  it("lands where the recording was started", () => {
    const { editor, insertNote } = recording(["a", "b", "c"], "b");

    insertNote(NOTE);
    expect(editor.insertBlocks).toHaveBeenCalledWith(NOTE, "b", "after");
  });

  it("lands at the end of the page when that place was deleted", () => {
    const { editor, document, insertNote } = recording(["a", "b", "c"], "b");

    document.splice(1, 1);
    insertNote(NOTE);
    expect(editor.insertBlocks).toHaveBeenCalledWith(NOTE, "c", "after");
  });
});
