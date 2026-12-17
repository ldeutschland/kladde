import type { MouseEvent } from "react";
import {
  insertOrUpdateBlockForSlashMenu,
  type BlockNoteEditor,
} from "@blocknote/core";
import {
  Info,
  Lightbulb,
  Pin,
  Siren,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import type { T, Word } from "../locale/locale";
import { CALLOUTS, LEADING_EMOJI } from "../notebook/pageMarkdown";
import { showContextMenu } from "../ui/ContextMenu";
import { BLOCK_SELECTOR } from "./selectionDom";

type Callout = (typeof CALLOUTS)[number];
type Block = NonNullable<ReturnType<BlockNoteEditor["getBlock"]>>;

interface CalloutLook {
  word: Word;
  Icon: LucideIcon;
  aliases: string[];
}

const CALLOUT_CONTENT =
  '.bn-block-content[data-content-type="quote"][data-background-color]:not([data-background-color="default"])';
const MENU_GAP = 4;
const LOOKS: Record<string, CalloutLook> = {
  NOTE: { word: "calloutNote", Icon: Info, aliases: ["note", "info"] },
  TIP: { word: "calloutTip", Icon: Lightbulb, aliases: ["tip", "tipp"] },
  IMPORTANT: {
    word: "calloutImportant",
    Icon: Pin,
    aliases: ["important", "wichtig"],
  },
  WARNING: {
    word: "calloutWarning",
    Icon: TriangleAlert,
    aliases: ["warning", "warnung"],
  },
  CAUTION: {
    word: "calloutCaution",
    Icon: Siren,
    aliases: ["caution", "achtung", "danger", "gefahr"],
  },
};

export const CALLOUT_KINDS = CALLOUTS.map((callout) => ({
  ...callout,
  ...LOOKS[callout.kind],
}));

export function insertCallout(editor: BlockNoteEditor, callout: Callout) {
  const block = insertOrUpdateBlockForSlashMenu(editor, {
    type: "quote",
    props: { backgroundColor: callout.color },
    content: callout.icon + " ",
  });

  editor.setTextCursorPosition(block, "end");
}

function leadingText(block: Block) {
  const first = Array.isArray(block.content) ? block.content[0] : undefined;

  return first?.type === "text" ? first : undefined;
}

function leadingIcon(block: Block) {
  if (block.type !== "quote" || block.props.backgroundColor === "default")
    return "";

  return LEADING_EMOJI.exec(leadingText(block)?.text ?? "")?.[0] ?? "";
}

export function setCalloutKind(
  editor: BlockNoteEditor,
  id: string,
  callout: Callout,
) {
  const block = editor.getBlock(id);
  const first = block && leadingText(block);
  const icon = block ? leadingIcon(block) : "";

  if (!block || !first || !icon || !Array.isArray(block.content)) return;
  const text = callout.icon + first.text.slice(icon.length);

  editor.updateBlock(block, {
    props: { backgroundColor: callout.color },
    content: [{ ...first, text }, ...block.content.slice(1)],
  });
}

function iconArea(content: Element, icon: string) {
  const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
  const first = walker.nextNode();

  if (!first || !(first as Text).data.startsWith(icon)) return null;
  const range = document.createRange();

  range.setStart(first, 0);
  range.setEnd(first, icon.length);

  return range.getBoundingClientRect();
}

function within(area: DOMRect, event: MouseEvent) {
  return (
    event.clientX >= area.left &&
    event.clientX <= area.right &&
    event.clientY >= area.top &&
    event.clientY <= area.bottom
  );
}

function clickedIcon(editor: BlockNoteEditor, event: MouseEvent) {
  const content = (event.target as Element).closest?.(CALLOUT_CONTENT);
  const id = content?.closest(BLOCK_SELECTOR)?.getAttribute("data-id");
  const block = id ? editor.getBlock(id) : undefined;
  const icon = block ? leadingIcon(block) : "";
  const area = content && icon ? iconArea(content, icon) : null;

  return block && area && within(area, event) ? { id: block.id, area } : null;
}

export function calloutMenu(
  event: MouseEvent<HTMLElement>,
  editor: BlockNoteEditor,
  t: T,
) {
  const clicked = editor.isEditable ? clickedIcon(editor, event) : null;

  if (!clicked) return false;
  const spot = {
    clientX: clicked.area.left,
    clientY: clicked.area.bottom + MENU_GAP,
    preventDefault: () => event.preventDefault(),
  };

  showContextMenu(
    spot,
    CALLOUT_KINDS.map((kind) => ({
      label: t(kind.word),
      icon: kind.Icon,
      run: () => setCalloutKind(editor, clicked.id, kind),
    })),
  );

  return true;
}
