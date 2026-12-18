import type { BlockNoteEditor, PartialBlock } from "@blocknote/core";

type AnyBlock = PartialBlock & { id?: string; children?: AnyBlock[] };

export function withoutIds(block: AnyBlock): AnyBlock {
  const { children, ...rest } = block;

  delete rest.id;

  return { ...rest, children: (children ?? []).map(withoutIds) };
}

function blocksAtCursor(editor: BlockNoteEditor) {
  return (
    editor.getSelection()?.blocks ?? [editor.getTextCursorPosition().block]
  );
}

export function duplicateAtCursor(editor: BlockNoteEditor) {
  const chosen = blocksAtCursor(editor);
  const last = chosen.at(-1);

  if (!last) return;
  const copies = editor.insertBlocks(
    chosen.map((block) => withoutIds(block as AnyBlock)),
    last.id,
    "after",
  );
  const lastCopy = copies.at(-1);

  if (lastCopy) editor.setTextCursorPosition(lastCopy.id, "end");
}

export function removeAtCursor(editor: BlockNoteEditor) {
  const chosen = blocksAtCursor(editor);
  const first = chosen[0];
  const last = chosen.at(-1);

  if (!first || !last) return;
  const after = editor.getNextBlock(last.id);
  const before =
    editor.getPrevBlock(first.id) ?? editor.getParentBlock(first.id);

  editor.removeBlocks(chosen.map((block) => block.id));
  if (after) editor.setTextCursorPosition(after.id, "start");
  else if (before) editor.setTextCursorPosition(before.id, "end");
}
