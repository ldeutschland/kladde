import { blocksToYXmlFragment } from "@blocknote/core/yjs";
import { addRow, quickNotesDatabase } from "../capture/destinations";
import { notebookLanguage, translator } from "../locale/locale";
import {
  blockEditor,
  blocks,
  markdown,
  writeMarkdown,
} from "../notebook/content";
import {
  MAX_TITLE,
  Notebook,
  type Entry,
  type Kind,
} from "../notebook/notebook";
import { clippedText } from "../notebook/clippedText";
import { pageBlocks, styleCallouts } from "../notebook/pageMarkdown";
import { command } from "../platform/native";

export const NOT_FOUND = "notFound";
export const INVALID = "invalid";
export const SHOWN_KINDS: Kind[] = ["page", "row", "database"];
const WRITABLE_KINDS: Kind[] = ["page", "row"];

export interface PageRef {
  space: string;
  id: string;
}

export interface PageInfo extends PageRef {
  title: string;
  kind: Kind;
  book: string;
}

export async function bookFor(open: Notebook, space: string | null) {
  if (!space || space === open.id) return open;
  const known = await command<[string, string][]>("spaces");

  if (!known.some(([id]) => id === space)) throw Error(NOT_FOUND);

  return Notebook.open(space);
}

export async function shownEntry(book: Notebook, id: string) {
  const entry = await book.load(id).catch(() => null);
  const page = book.pages.get(id);

  if (!entry || !page || page.archived || !SHOWN_KINDS.includes(page.kind))
    throw Error(NOT_FOUND);

  return entry;
}

function pageInfo(book: Notebook, entry: Entry): PageInfo {
  return {
    space: book.id,
    id: entry.id,
    title: book.pages.get(entry.id)?.title ?? "",
    kind: entry.kind,
    book: book.title,
  };
}

export async function saveQuickNote(book: Notebook, text: string) {
  const body = text.trim();
  const title = clippedText(body.split("\n")[0], MAX_TITLE);
  const t = translator(notebookLanguage(book));
  const row = addRow(book, await quickNotesDatabase(book, t), title);

  writeMarkdown(row, body);
  await book.flush();

  return pageInfo(book, row);
}

export async function savePage(book: Notebook, title: string, text: string) {
  const entry = book.add(title.trim(), "page");
  const body = text.trim();

  if (body) {
    writeMarkdown(entry, body, styleCallouts);
    entry.doc.getMap("meta").set("text", markdown(entry));
  }

  await book.flush();

  return pageInfo(book, entry);
}

export async function appendToPage(book: Notebook, id: string, text: string) {
  const entry = await shownEntry(book, id);

  if (!WRITABLE_KINDS.includes(entry.kind)) throw Error(INVALID);
  const extended = [...blocks(entry), ...pageBlocks(text.trim())];

  entry.doc.transact(() => {
    blocksToYXmlFragment(
      blockEditor(),
      extended,
      entry.doc.getXmlFragment("blocks"),
    );
    entry.doc.getMap("meta").set("text", markdown(entry));
  });
  await book.flush();

  return pageInfo(book, entry);
}
