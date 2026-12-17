import { describe, expect, it } from "vitest";
import { BlockNoteEditor, type PartialBlock } from "@blocknote/core";
import {
  duplicateAtCursor,
  removeAtCursor,
  withoutIds,
} from "../../src/editor/blockActions";

function paragraph(
  id: string,
  text: string,
  children: PartialBlock[] = [],
): PartialBlock {
  return { id, type: "paragraph", content: text, children };
}

function editorWith(blocks: PartialBlock[]) {
  return BlockNoteEditor.create({ initialContent: blocks });
}

function threeLines() {
  return editorWith([
    paragraph("a", "Eins", [paragraph("a1", "Unterpunkt")]),
    paragraph("b", "Zwei"),
    paragraph("c", "Drei"),
  ]);
}

function texts(blocks: BlockNoteEditor["document"]) {
  return blocks.map((block) =>
    (block.content as { text: string }[]).map((part) => part.text).join(""),
  );
}

function cursorBlock(editor: BlockNoteEditor) {
  return editor.getTextCursorPosition().block.id;
}

describe("copying blocks", () => {
  it("drops the ids of a block and all its children without changing it", () => {
    const original = paragraph("a", "Eins", [
      paragraph("a1", "Kind", [paragraph("a2", "Enkel")]),
    ]);

    expect(withoutIds(original as never)).toEqual({
      type: "paragraph",
      content: "Eins",
      children: [
        {
          type: "paragraph",
          content: "Kind",
          children: [{ type: "paragraph", content: "Enkel", children: [] }],
        },
      ],
    });
    expect(original.id).toBe("a");
    expect(original.children?.[0].id).toBe("a1");
  });
});

describe("duplicating at the cursor", () => {
  it("puts a copy right after the block and the cursor into the copy", () => {
    const editor = threeLines();

    editor.setTextCursorPosition("b", "start");
    duplicateAtCursor(editor);

    const copy = editor.document[2];

    expect(texts(editor.document)).toEqual(["Eins", "Zwei", "Zwei", "Drei"]);
    expect(copy.id).not.toBe("b");
    expect(cursorBlock(editor)).toBe(copy.id);
  });

  it("copies every selected block with its children after the last one", () => {
    const editor = threeLines();

    editor.setSelection("a", "b");
    duplicateAtCursor(editor);

    const ids = editor.document.map((block) => block.id);
    const copiedChild = editor.document[2].children[0];

    expect(texts(editor.document)).toEqual([
      "Eins",
      "Zwei",
      "Eins",
      "Zwei",
      "Drei",
    ]);
    expect(new Set(ids).size).toBe(ids.length);
    expect(texts([copiedChild])).toEqual(["Unterpunkt"]);
    expect(copiedChild.id).not.toBe("a1");
  });
});

describe("removing at the cursor", () => {
  it("removes every selected block and moves the cursor to the next one", () => {
    const editor = threeLines();

    editor.setSelection("a", "b");
    removeAtCursor(editor);

    expect(editor.document.map((block) => block.id)).toEqual(["c"]);
    expect(cursorBlock(editor)).toBe("c");
  });

  it("falls back to the block before it, or to the parent of a lone child", () => {
    const last = threeLines();
    const child = threeLines();

    last.setTextCursorPosition("c", "start");
    removeAtCursor(last);
    child.setTextCursorPosition("a1", "start");
    removeAtCursor(child);

    expect(cursorBlock(last)).toBe("b");
    expect(child.getBlock("a")?.children).toEqual([]);
    expect(cursorBlock(child)).toBe("a");
  });
});
