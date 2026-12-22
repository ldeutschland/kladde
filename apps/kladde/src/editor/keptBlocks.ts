import type { BlockNoteEditor, PartialBlock } from "@blocknote/core";
import { blocks, markdown, replaceBlocks } from "../notebook/content";
import type { Entry } from "../notebook/notebook";
import { blockElement, isElement, locateBlock } from "../files/fileEdits";

type Blocks = ReturnType<typeof blocks>;
type Place = "before" | "after";

export interface EditedPage {
  editor: BlockNoteEditor;
  entry: Entry;
}

export function keepFileUrl(entry: Entry, block: string, url: string) {
  const file = blockElement(entry, block)?.toArray().find(isElement);

  if (file?.getAttribute("url") === "") file.setAttribute("url", url);
}

function insertIntoPage(
  entry: Entry,
  added: Blocks,
  reference: string,
  place: Place,
) {
  const all = blocks(entry);
  const [siblings, index] = locateBlock(all, reference) ?? [all, all.length];

  siblings.splice(place === "after" ? index + 1 : index, 0, ...added);
  entry.doc.transact(() => {
    replaceBlocks(entry, all);
    entry.doc.getMap("meta").set("text", markdown(entry));
  });
}

export function insertKeptBlocks(
  { editor, entry }: EditedPage,
  added: PartialBlock[],
  reference: string,
  place: Place,
) {
  const inserted = editor.insertBlocks(added, reference, place);
  const [first] = inserted;

  if (first && !blockElement(entry, first.id))
    insertIntoPage(entry, inserted as Blocks, reference, place);

  return inserted;
}
