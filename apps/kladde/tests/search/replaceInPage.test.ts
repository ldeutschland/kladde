import { describe, expect, it, vi } from "vitest";
import { BlockNoteEditor } from "@blocknote/core";
import { matchesWithin, replaceRanges } from "../../src/search/replaceInPage";

interface FakeNode {
  parentElement: { closest: (selector: string) => object | null };
}

type Span = [number, number];
type Change = Parameters<BlockNoteEditor["transact"]>[0];

const TYPED: FakeNode = { parentElement: { closest: () => null } };
const LOCKED: FakeNode = { parentElement: { closest: () => ({}) } };
const OUTSIDE: FakeNode = { parentElement: { closest: () => null } };

function editorWith(...lines: string[]) {
  return BlockNoteEditor.create({
    initialContent: lines.map((text) => ({
      type: "paragraph" as const,
      content: text,
    })),
  });
}

function inView(editor: BlockNoteEditor, editable = true) {
  const view = {
    dom: { contains: (node: FakeNode) => node !== OUTSIDE },
    posAtDOM: (_node: FakeNode, offset: number) => offset,
  };
  const transact = vi.fn((change: Change) => editor.transact(change));
  const shown = {
    isEditable: editable,
    prosemirrorView: view,
    transact,
    get prosemirrorState() {
      return editor.prosemirrorState;
    },
  };

  return { shown: shown as unknown as BlockNoteEditor, transact };
}

function spansOf(editor: BlockNoteEditor, word: string) {
  const spans: Span[] = [];

  editor.prosemirrorState.doc.descendants((node, position) => {
    const text = node.isText ? (node.text ?? "") : "";

    for (let at = text.indexOf(word); at >= 0; at = text.indexOf(word, at + 1))
      spans.push([position + at, position + at + word.length]);
  });

  return spans;
}

function range([from, to]: Span, node = TYPED) {
  return {
    startContainer: node,
    startOffset: from,
    endContainer: node,
    endOffset: to,
  } as unknown as Range;
}

function texts(editor: BlockNoteEditor) {
  return editor.document.map((block) =>
    (block.content as { text: string }[]).map((part) => part.text).join(""),
  );
}

describe("replacing in a page", () => {
  it("replaces every match in one step, from the last to the first", () => {
    const editor = editorWith("Hallo Welt Hallo", "Noch ein Hallo");
    const { shown, transact } = inView(editor);
    const ranges = spansOf(editor, "Hallo").map((span) => range(span));

    expect(replaceRanges(shown, ranges, "Servus!")).toBe(3);
    expect(texts(editor)).toEqual(["Servus! Welt Servus!", "Noch ein Servus!"]);
    expect(transact).toHaveBeenCalledTimes(1);
  });

  it("deletes the matches when the replacement is empty", () => {
    const editor = editorWith("Hallo Welt");
    const { shown } = inView(editor);

    replaceRanges(
      shown,
      spansOf(editor, "Hallo ").map((span) => range(span)),
      "",
    );

    expect(texts(editor)).toEqual(["Welt"]);
  });

  it("skips matches in locked parts, outside the page, across blocks or empty", () => {
    const editor = editorWith("Hallo Welt", "Hallo Mond");
    const { shown } = inView(editor);
    const [first, second] = spansOf(editor, "Hallo");
    const skipped = [
      range(first, LOCKED),
      range(first, OUTSIDE),
      range([first[0], second[1]]),
      range([second[0], second[0]]),
    ];

    expect(replaceRanges(shown, skipped, "Servus")).toBe(0);
    expect(replaceRanges(shown, [...skipped, range(second)], "Servus")).toBe(1);
    expect(texts(editor)).toEqual(["Hallo Welt", "Servus Mond"]);
  });

  it("changes nothing in a read-only page", () => {
    const editor = editorWith("Hallo Welt");
    const { shown, transact } = inView(editor, false);
    const ranges = spansOf(editor, "Hallo").map((span) => range(span));

    expect(replaceRanges(shown, ranges, "Servus")).toBe(0);
    expect(transact).not.toHaveBeenCalled();
    expect(texts(editor)).toEqual(["Hallo Welt"]);
  });
});

describe("matches within a replacement", () => {
  it("counts the term again in the new text, ignoring case and accents", () => {
    expect(matchesWithin("Café CAFE cafe", "cafe")).toBe(3);
    expect(matchesWithin("Servus", "hallo")).toBe(0);
    expect(matchesWithin("a b", " ")).toBe(0);
  });
});
