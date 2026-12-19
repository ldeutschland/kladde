import { blocksToYXmlFragment } from "@blocknote/core/yjs";
import type { Entry, Kind, Notebook } from "../notebook/notebook";
import { notebookLanguage, translator, type T } from "../locale/locale";
import { blockEditor, blocks, markdown } from "../notebook/content";
import { clippedText } from "../notebook/clippedText";
import { pageBlocks } from "../notebook/pageMarkdown";
import { command } from "../platform/native";
import { blockTypeFor, recordFile } from "../files/attachments";
import { checkedSaved } from "../drive/nativePicking";
import { bookFor } from "../appShortcuts/shortcutPages";
import {
  ensureInbox,
  finishShared,
  importShared,
  type SharedDriveItem,
} from "../drive/sharedDrive";
import { addRow, quickNotesDatabase } from "./destinations";
import { clipBlocks, fileClip, readInbound, type Inbound } from "./clipper";
import { isDrivePlace, type Routing, type SharePlace } from "./shareRouting";

export interface RoutedItem extends SharedDriveItem {
  share: Routing;
}

export interface Filed {
  space: string;
  id: string;
  place: string;
  kind: Kind;
  count: number;
}

export interface Desk {
  book: Notebook;
  t: T;
  drive: () => Promise<Notebook>;
  driveOff: () => Promise<boolean>;
  books: Map<string, Promise<Notebook>>;
  attempts: Map<string, number>;
  driveWaiting: boolean;
  later: boolean;
}

interface Target {
  book: Notebook;
  entry: Entry;
  created: boolean;
}

interface Placed {
  book: Notebook;
  id: string;
  created: boolean;
}

type Outcome = "filed" | "skipped" | "later";

type Block = ReturnType<typeof pageBlocks>[number];

const ARRIVED = "arrived";
const MAX_ARRIVED = 64;
const MAX_FILE_NAME = 255;
const MAX_CLIP_ATTEMPTS = 3;
const RETRY = "retry:";
const UNREADABLE = "unreadable";
const FALLBACK_TYPE = "application/octet-stream";
const PAGE_KINDS: Kind[] = ["page", "row"];

export function batches(items: RoutedItem[]) {
  const grouped = new Map<string, RoutedItem[]>();

  for (const item of items)
    grouped.set(item.share.batch, [
      ...(grouped.get(item.share.batch) ?? []),
      item,
    ]);

  return [...grouped.values()].map((group) =>
    group.sort((a, b) => a.share.index - b.share.index),
  );
}

function notebookFor(desk: Desk, space: string | null) {
  if (!space || space === desk.book.id) return Promise.resolve(desk.book);
  const known = desk.books.get(space);

  if (known) return known;
  const opened = bookFor(desk.book, space).catch(() => desk.book);

  desk.books.set(space, opened);

  return opened;
}

function placeSpace(place: SharePlace) {
  return "space" in place ? place.space : null;
}

function openPage(book: Notebook, id: string, kinds: Kind[]) {
  const page = book.pages.get(id);

  return !!page && !page.archived && kinds.includes(page.kind);
}

async function entryOf(
  book: Notebook,
  batch: string,
  make: (id?: string) => Entry,
) {
  const known = book.pages.get(batch);

  if (!known) return make(batch);
  if (known.archived) return make();

  return book.load(batch);
}

async function newEntry(
  book: Notebook,
  batch: string,
  make: (id?: string) => Entry,
): Promise<Target> {
  return { book, entry: await entryOf(book, batch, make), created: true };
}

async function quickNote(book: Notebook, title: string, batch: string) {
  const t = translator(notebookLanguage(book));
  const db = await quickNotesDatabase(book, t);

  return newEntry(book, batch, (id) => addRow(book, db, title, id));
}

async function targetFor(book: Notebook, routing: Routing): Promise<Target> {
  const { batch, title, place } = routing;

  if (place.kind === "page" && openPage(book, place.id, PAGE_KINDS))
    return { book, entry: await book.load(place.id), created: false };
  if (place.kind === "notebook")
    return newEntry(book, batch, (id) => book.add(title, "page", null, id));
  if (place.kind !== "database" || !openPage(book, place.id, ["database"]))
    return quickNote(book, title, batch);
  const db = await book.load(place.id);

  return newEntry(book, batch, (id) => addRow(book, db, title, id));
}

function arrivedIn(entry: Entry) {
  const value = entry.doc.getMap("meta").get(ARRIVED);

  return Array.isArray(value)
    ? value.filter((id): id is string => typeof id === "string")
    : [];
}

function append(entry: Entry, item: RoutedItem, made: Block[]) {
  const fragment = entry.doc.getXmlFragment("blocks");
  const meta = entry.doc.getMap("meta");

  entry.doc.transact(() => {
    blocksToYXmlFragment(blockEditor(), [...blocks(entry), ...made], fragment);
    meta.set("text", markdown(entry));
    meta.set(ARRIVED, [...arrivedIn(entry), item.id].slice(-MAX_ARRIVED));
  });
}

async function fileBlock(target: Target, item: RoutedItem) {
  const saved = checkedSaved(
    await command<unknown>("share_import_attachment", {
      id: item.id,
      space: target.book.id,
      doc: target.entry.id,
    }),
  );

  if (!saved) throw Error(UNREADABLE);
  const type = item.type || FALLBACK_TYPE;
  const name = clippedText(item.name, MAX_FILE_NAME);
  const file = recordFile(target.entry, saved, {
    type,
    name,
    size: saved.size,
  });

  return {
    type: blockTypeFor(type),
    props: { name, url: "kladde-file:" + file },
  } as unknown as Block;
}

function retriesLater(desk: Desk, item: RoutedItem, problem: unknown) {
  const tried = desk.attempts.get(item.id) ?? 0;

  if (!String(problem).includes(RETRY) || tried >= MAX_CLIP_ATTEMPTS)
    return false;
  desk.attempts.set(item.id, tried + 1);
  desk.later = true;

  return true;
}

async function clipOf(desk: Desk, item: RoutedItem): Promise<Inbound | null> {
  const read = (plain: boolean) =>
    command<unknown>("shared_clip", { id: item.id, plain }).then(readInbound);

  try {
    return await read(false);
  } catch (problem) {
    if (retriesLater(desk, item, problem)) return null;

    return read(true);
  }
}

async function sharedText(item: RoutedItem) {
  const text = await command<unknown>("shared_text", { id: item.id });

  if (typeof text !== "string") throw Error(UNREADABLE);

  return pageBlocks(text.trim());
}

async function madeBlocks(desk: Desk, target: Target, item: RoutedItem) {
  if (item.share.content === "text") return sharedText(item);
  if (item.share.content === "file") return [await fileBlock(target, item)];
  const inbound = await clipOf(desk, item);

  return inbound && clipBlocks(target.book, target.entry, inbound);
}

async function fileInto(
  desk: Desk,
  target: Target,
  item: RoutedItem,
): Promise<Outcome> {
  if (arrivedIn(target.entry).includes(item.id)) return "filed";
  const made = await madeBlocks(desk, target, item);

  if (!made) return "later";
  append(target.entry, item, made);
  await target.book.flush();

  return "filed";
}

function unreadable(problem: unknown) {
  return String(problem).toLowerCase().includes(UNREADABLE);
}

async function settle(item: RoutedItem, work: () => Promise<Outcome>) {
  let outcome: Outcome = "skipped";

  try {
    outcome = await work();
  } catch (problem) {
    if (!unreadable(problem)) throw problem;
  }

  if (outcome !== "later") await finishShared(item.id);

  return outcome;
}

function placeTitle({ book, id, created }: Placed) {
  const page = book.pages.get(id);

  if (page?.kind === "row") return book.pages.get(page.parent ?? "")?.title;
  if (created) return book.title;

  return page?.title;
}

function filed(placed: Placed, count: number, t: T): Filed | null {
  const page = placed.book.pages.get(placed.id);

  if (!count || !page) return null;

  return {
    space: placed.book.id,
    id: placed.id,
    place: placeTitle(placed) || t("untitled"),
    kind: page.kind,
    count,
  };
}

async function clipDatabase(book: Notebook, place: SharePlace) {
  if (place.kind !== "database" || !openPage(book, place.id, ["database"]))
    return undefined;

  return book.load(place.id);
}

async function clipRow(
  desk: Desk,
  book: Notebook,
  item: RoutedItem,
): Promise<Outcome> {
  const inbound = await clipOf(desk, item);

  if (!inbound) return "later";
  const database = await clipDatabase(book, item.share.place);
  const t = translator(notebookLanguage(book));

  await fileClip(book, inbound, t, item.share.batch, database);

  return "filed";
}

async function fileClipRow(desk: Desk, book: Notebook, item: RoutedItem) {
  const outcome = await settle(item, () => clipRow(desk, book, item));
  const placed = { book, id: item.share.batch, created: true };

  return outcome === "filed" ? filed(placed, 1, desk.t) : null;
}

function clipsIntoRows(items: RoutedItem[]) {
  const { place } = items[0].share;

  return (
    items.length === 1 &&
    items[0].share.content === "clip" &&
    (place.kind === "webClips" || place.kind === "database")
  );
}

async function fileNotebookBatch(desk: Desk, items: RoutedItem[]) {
  const { place } = items[0].share;
  const book = await notebookFor(desk, placeSpace(place));

  if (clipsIntoRows(items)) return fileClipRow(desk, book, items[0]);
  const target = await targetFor(book, items[0].share);
  let count = 0;

  await book.flush();

  for (const item of items) {
    const outcome = await settle(item, () => fileInto(desk, target, item));

    if (outcome === "later") break;
    if (outcome === "filed") count += 1;
  }

  const placed = { book, id: target.entry.id, created: target.created };

  return filed(placed, count, desk.t);
}

async function driveFolder(drive: Notebook, place: SharePlace, t: T) {
  if (place.kind === "folder" && place.space === drive.id) {
    if (place.id === drive.id) return null;
    if (openPage(drive, place.id, ["folder"])) return place.id;
  }

  return ensureInbox(drive, t("driveInbox"));
}

async function fileDriveBatch(desk: Desk, items: RoutedItem[]) {
  if (await desk.driveOff()) {
    desk.driveWaiting = true;

    return null;
  }

  const drive = await desk.drive();
  const folder = await driveFolder(drive, items[0].share.place, desk.t);
  const count = await importShared(drive, items, folder);
  const title = folder ? drive.pages.get(folder)?.title : "Drive";

  if (!count) return null;

  return {
    space: drive.id,
    id: folder ?? drive.id,
    place: title || "Drive",
    kind: "folder" as const,
    count,
  };
}

export function fileBatch(desk: Desk, items: RoutedItem[]) {
  return isDrivePlace(items[0].share.place)
    ? fileDriveBatch(desk, items)
    : fileNotebookBatch(desk, items);
}
