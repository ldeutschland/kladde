import type { BlockNoteEditor } from "@blocknote/core";
import type { Word } from "../locale/locale";

export const COLORS = [
  "gray",
  "brown",
  "red",
  "orange",
  "yellow",
  "green",
  "blue",
  "purple",
  "pink",
] as const;

export type Color = (typeof COLORS)[number];
export type ColorTarget = "textColor" | "backgroundColor";

type DocNode = BlockNoteEditor["prosemirrorState"]["doc"];
type Mark = DocNode["marks"][number];

export const COLOR_WORDS: Record<Color, Word> = {
  gray: "colorGray",
  brown: "colorBrown",
  red: "colorRed",
  orange: "colorOrange",
  yellow: "colorYellow",
  green: "colorGreen",
  blue: "colorBlue",
  purple: "colorPurple",
  pink: "colorPink",
};

const KNOWN_COLORS: ReadonlySet<string> = new Set(COLORS);
const PEN_KEY = "kladde-highlighter";
const DEFAULT_PEN: Color = "yellow";

export function isColor(value: unknown): value is Color {
  return typeof value === "string" && KNOWN_COLORS.has(value);
}

export function penColor(): Color {
  try {
    const stored = localStorage.getItem(PEN_KEY);

    return isColor(stored) ? stored : DEFAULT_PEN;
  } catch {
    return DEFAULT_PEN;
  }
}

function rememberPen(color: Color) {
  try {
    localStorage.setItem(PEN_KEY, color);
  } catch {
    return;
  }
}

function colorStyle(target: ColorTarget, color: string) {
  return target === "textColor"
    ? { textColor: color }
    : { backgroundColor: color };
}

export function activeColor(editor: BlockNoteEditor, target: ColorTarget) {
  const value = editor.getActiveStyles()[target];

  return isColor(value) ? value : null;
}

export function applyColor(
  editor: BlockNoteEditor,
  target: ColorTarget,
  color: Color | null,
) {
  if (!editor.isEditable) return;

  if (color === null) {
    editor.removeStyles(colorStyle(target, ""));

    return;
  }

  if (target === "backgroundColor") rememberPen(color);
  editor.addStyles(colorStyle(target, color));
}

function isHighlightMark(mark: Mark) {
  return (
    mark.type.name === "backgroundColor" && isColor(mark.attrs.stringValue)
  );
}

function canHighlight(node: DocNode, parent: DocNode | null) {
  const highlight = node.type.schema.marks.backgroundColor;

  if (!highlight || !parent?.type.allowsMarkType(highlight)) return false;

  return !node.marks.some(
    (mark) => mark.type !== highlight && mark.type.excludes(highlight),
  );
}

function selectedTexts(editor: BlockNoteEditor) {
  const { doc, selection } = editor.prosemirrorState;
  const texts: DocNode[] = [];

  for (const { $from, $to } of selection.ranges) {
    doc.nodesBetween($from.pos, $to.pos, (node, _pos, parent) => {
      if (node.isText && canHighlight(node, parent)) texts.push(node);
    });
  }

  return texts;
}

export function isHighlighted(editor: BlockNoteEditor) {
  if (editor.prosemirrorState.selection.empty)
    return activeColor(editor, "backgroundColor") !== null;

  const texts = selectedTexts(editor);

  return (
    texts.length > 0 && texts.every((text) => text.marks.some(isHighlightMark))
  );
}

export function toggleHighlight(editor: BlockNoteEditor) {
  const color = isHighlighted(editor) ? null : penColor();

  applyColor(editor, "backgroundColor", color);
}
