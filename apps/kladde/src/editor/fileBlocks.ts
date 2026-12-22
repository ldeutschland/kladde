import type { BlockNoteEditor } from "@blocknote/core";
import { fileBlockType } from "../files/attachments";

export function isEmptyParagraph(block: { type: string; content?: unknown }) {
  return (
    block.type === "paragraph" &&
    Array.isArray(block.content) &&
    block.content.length === 0
  );
}

type Anchor = BlockNoteEditor["document"][number];

interface PlacedFile {
  file: File;
  id: string;
}

function placeFile(
  editor: BlockNoteEditor,
  file: File,
  anchor: Anchor,
): PlacedFile {
  const block = { type: fileBlockType(file), props: { name: file.name } };
  const { id } = isEmptyParagraph(anchor)
    ? editor.updateBlock(anchor, block)
    : editor.insertBlocks([block], anchor, "after")[0];

  return { file, id };
}

async function storeFile(editor: BlockNoteEditor, { file, id }: PlacedFile) {
  if (!editor.getBlock(id)) return;
  const url = await editor.uploadFile?.(file, id).catch(() => undefined);

  if (typeof url === "string" && editor.getBlock(id))
    editor.updateBlock(id, { props: { url } });
}

export async function appendFiles(editor: BlockNoteEditor, files: File[]) {
  const placed = files.flatMap((file) => {
    const last = editor.document.at(-1);

    return last ? [placeFile(editor, file, last)] : [];
  });

  for (const file of placed) await storeFile(editor, file);
}

export function insertFileAtCursor(editor: BlockNoteEditor, file: File) {
  const { block } = editor.getTextCursorPosition();

  return storeFile(editor, placeFile(editor, file, block));
}
