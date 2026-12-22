import type { BlockNoteEditor } from "@blocknote/core";
import type { Entry, Notebook } from "../notebook/notebook";
import { blockTypeFor, copyFile } from "../files/attachments";
import { insertKeptBlocks, type EditedPage } from "./keptBlocks";
import { insertPageParagraph } from "./pageLinks";

export const MAX_DROPPED_LINKS = 50;
export const MAX_COPY_BYTES = 512 * 1024 * 1024;
export const TOO_LARGE_TO_COPY = "Too large to copy";

type Place = "before" | "after";

export function insertDriveLinks(
  editor: BlockNoteEditor,
  ids: string[],
  reference: string,
  place: Place,
) {
  let anchor = reference;
  let where = place;

  for (const id of ids.slice(0, MAX_DROPPED_LINKS)) {
    anchor = insertPageParagraph(editor, id, anchor, where).id;
    where = "after";
  }

  return anchor === reference ? null : anchor;
}

export interface CopiedFile {
  url: string;
  name: string;
  type: string;
}

export async function copyDriveFile(
  book: Notebook,
  entry: Entry,
  id: string,
): Promise<CopiedFile | null> {
  const [{ existingDrive }, { driveItem }, { fileState }] = await Promise.all([
    import("../drive/useDrive"),
    import("../drive/drive"),
    import("../drive/revisions"),
  ]);
  const drive = await existingDrive();
  const source = drive && (await drive.load(id));
  const current = source?.kind === "file" ? fileState(source).current : null;

  if (!drive || !source || !current) return null;
  const page = drive.pages.get(id);
  const name = (page && driveItem(page)?.name) ?? current.name;

  if (current.size > MAX_COPY_BYTES) throw Error(TOO_LARGE_TO_COPY);
  await book.flush();
  const copied = await copyFile(drive, source, book, entry, current.id, name);

  return copied
    ? { url: "kladde-file:" + copied, name, type: current.type }
    : null;
}

function insertCopiedFile(
  target: EditedPage,
  copied: CopiedFile,
  reference: string,
  place: Place,
) {
  const block = {
    type: blockTypeFor(copied.type),
    props: { name: copied.name, url: copied.url },
  };

  return insertKeptBlocks(target, [block], reference, place)[0].id;
}

export interface CopyTarget extends EditedPage {
  book: Notebook;
}

export async function insertDriveCopies(
  target: CopyTarget,
  ids: string[],
  reference: string,
  place: Place,
) {
  let anchor = reference;
  let where = place;

  for (const id of ids.slice(0, MAX_DROPPED_LINKS)) {
    const copied = await copyDriveFile(target.book, target.entry, id);

    if (!copied) continue;
    anchor = insertCopiedFile(target, copied, anchor, where);
    where = "after";
  }
}

export function copyProblemWord(error: unknown) {
  return String(error).includes(TOO_LARGE_TO_COPY)
    ? ("driveCopyTooLarge" as const)
    : ("uploadFailed" as const);
}
