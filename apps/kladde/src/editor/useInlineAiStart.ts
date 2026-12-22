import { useState, type RefObject } from "react";
import type { Block, BlockNoteEditor } from "@blocknote/core";
import type { T, Word } from "../locale/locale";
import type { InlineStart } from "../inlineAi/actions";
import { findBlock } from "./selectionDom";

const MENU_GAP = 4;

interface InlineOptions {
  editor: BlockNoteEditor;
  section: RefObject<HTMLElement | null>;
  excluded: boolean;
  t: T;
  notify: (text: string) => void;
}

function chosenBlocks(editor: BlockNoteEditor) {
  const selected = editor.getSelection()?.blocks;

  return selected?.length ? selected : [editor.getTextCursorPosition().block];
}

function countBlocks(blocks: Block[]): number {
  return blocks.reduce(
    (total, block) => total + 1 + countBlocks(block.children),
    0,
  );
}

function leavesTextUnselected(editor: BlockNoteEditor, chosen: Block[]) {
  if (!editor.getSelectedText()) return false;
  const cut = editor.getSelectionCutBlocks();

  if (cut.blockCutAtStart || cut.blockCutAtEnd) return true;

  return countBlocks(cut.blocks as Block[]) < countBlocks(chosen);
}

function menuTop(section: HTMLElement | null, blockId: string) {
  const element = section && findBlock(section, blockId);
  const frame = section?.getBoundingClientRect();
  const rect = element?.getBoundingClientRect();

  return frame && rect ? rect.bottom - frame.top + MENU_GAP : 0;
}

export function useInlineAiStart(options: InlineOptions) {
  const { editor, section } = options;
  const [inline, setInline] = useState<InlineStart | null>(null),
    [opening, setOpening] = useState(0);

  function start(action?: Word) {
    if (options.excluded) {
      options.notify(options.t("aiExcludedPage"));

      return;
    }

    const blocks = chosenBlocks(editor);
    const last = blocks[blocks.length - 1];

    setOpening(opening + 1);
    setInline({
      top: menuTop(section.current, last.id),
      selection: editor.getSelectedText(),
      blocks: blocks.map((block) => block.id),
      partial: leavesTextUnselected(editor, blocks),
      action,
    });
  }

  function close() {
    setInline(null);
    editor.focus();
  }

  return { inline, opening, start, close, dismiss: () => setInline(null) };
}

export type InlineAiStart = ReturnType<typeof useInlineAiStart>;
