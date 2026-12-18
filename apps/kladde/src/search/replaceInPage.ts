import type { BlockNoteEditor } from "@blocknote/core";
import { fold } from "./reveal";

const LOCKED = "[contenteditable='false']";

interface Span {
  from: number;
  to: number;
}

function typedInto(node: Node) {
  return !node.parentElement?.closest(LOCKED);
}

function spanOf(editor: BlockNoteEditor, range: Range): Span | null {
  const view = editor.prosemirrorView;
  const { startContainer: start, endContainer: end } = range;

  if (!view?.dom.contains(start) || !view.dom.contains(end)) return null;
  if (!typedInto(start) || !typedInto(end)) return null;
  const from = view.posAtDOM(start, range.startOffset);
  const to = view.posAtDOM(end, range.endOffset);
  const { doc } = editor.prosemirrorState;

  if (from >= to || !doc.resolve(from).sameParent(doc.resolve(to))) return null;

  return { from, to };
}

export function replaceRanges(
  editor: BlockNoteEditor,
  ranges: Range[],
  text: string,
) {
  if (!editor.isEditable) return 0;
  const spans = ranges
    .map((range) => spanOf(editor, range))
    .filter((span): span is Span => !!span)
    .sort((first, second) => second.from - first.from);

  if (!spans.length) return 0;
  editor.transact((tr) => {
    for (const { from, to } of spans) {
      if (text) tr.insertText(text, from, to);
      else tr.delete(from, to);
    }
  });

  return spans.length;
}

export function matchesWithin(text: string, query: string) {
  const term = fold(query);

  return term.trim() ? fold(text).split(term).length - 1 : 0;
}
