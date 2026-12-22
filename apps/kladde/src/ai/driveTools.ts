import { mayMove, treeParent, type Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { readPassage, semanticContent, type SearchHit } from "../search/search";
import { loadPolicy } from "./assistant";
import {
  DRIVE_TITLE,
  childPages,
  createFolder,
  driveItem,
  driveName,
  drivePlace,
  renameItem,
  type DriveItem,
} from "../drive/drive";
import { moveAll } from "../drive/driveActions";
import {
  NO_FILTERS,
  fusedFound,
  meaningFound,
  searchDrive,
  type DriveFound,
} from "../drive/searching";
import { existingDrive } from "../drive/useDrive";
import { isFixedDriveFolder } from "../drive/fixedDriveFolders";
import { HOLDS_LOCKED_PAGES, textArg, type ToolArgs } from "./toolArguments";
import type { AgentRun } from "./AgentRun";
import { shortened } from "./approvals";

const TREE_PAGE_SIZE = 50;
const MAX_MATCHES = 25;
const MAX_FOLDER_DEPTH = 8;
const FOLDER_PATH = 512;
const ID_LENGTH = 36;
const NAME_LENGTH = 200;

export async function driveForAi(): Promise<Notebook | null> {
  try {
    const drive = await existingDrive();

    if (!drive) return null;
    const policy = await loadPolicy(drive.id);

    return policy.enabled ? drive : null;
  } catch {
    return null;
  }
}

export function isDriveTarget(run: AgentRun, id: unknown) {
  const drive = run.drive;

  return (
    !!drive &&
    typeof id === "string" &&
    (id === drive.id || drive.pages.has(id)) &&
    !run.book.pages.has(id)
  );
}

export function driveItemFor(run: AgentRun, id: string): DriveItem | null {
  const drive = run.drive;
  const page = drive?.pages.get(id);
  const item = page && driveItem(page);

  if (!item || item.archived || run.excluded(id)) return null;

  return item;
}

function chosenFolder(run: AgentRun, id: unknown) {
  const drive = run.drive!;

  if (id === undefined || id === "" || id === drive.id) return null;
  const folder = driveItemFor(run, String(id));

  if (folder?.kind !== "folder") throw Error("Unknown Drive folder");

  return folder.id;
}

function shownParent(drive: Notebook, id: string) {
  const page = drive.pages.get(id);

  return (page && treeParent(drive.pages, page)) ?? drive.id;
}

function shownItem(run: AgentRun, item: DriveItem) {
  run.shared.add(item.id);

  return {
    id: item.id,
    title: item.name,
    parent: shownParent(run.drive!, item.id),
    kind: item.kind,
    size: item.kind === "file" ? item.size : undefined,
    type: item.kind === "file" ? item.type || undefined : undefined,
  };
}

export function driveTree(run: AgentRun, args: ToolArgs) {
  const folder = chosenFolder(run, args.parent);
  const offset = Number(args.offset ?? 0);

  return childPages(run.drive!, folder)
    .flatMap((page) => driveItemFor(run, page.id) ?? [])
    .slice(offset, offset + TREE_PAGE_SIZE)
    .map((item) => shownItem(run, item));
}

function hiddenDriveIds(run: AgentRun) {
  return [...run.drive!.pages.keys()].filter((id) => run.excluded(id));
}

async function driveFound(run: AgentRun, query: string, folder: string | null) {
  const drive = run.drive!;
  const words = searchDrive(drive, query, NO_FILTERS, folder, 0, DRIVE_TITLE);
  const similar = semanticContent(
    drive.id,
    query,
    folder ?? undefined,
    hiddenDriveIds(run),
  ).then((hits) => meaningFound(drive, hits, DRIVE_TITLE));
  const [found, meant] = await Promise.all([
    words.then((results) => results.found),
    similar,
  ]);

  return fusedFound([found, meant]);
}

function driveMatch(run: AgentRun, { item, hit, place }: DriveFound) {
  run.shared.add(item.id);

  return {
    id: item.id,
    title: item.name,
    file: item.kind === "file" ? (hit.file ?? item.revision ?? null) : null,
    offset: hit.offset,
    name: item.name,
    snippet: hit.snippet || (hit.label ? hit.matched : ""),
    drive: place,
  };
}

export async function driveMatches(
  run: AgentRun,
  query: string,
  parent: unknown,
) {
  const folder = chosenFolder(run, parent);
  const found = await driveFound(run, query, folder);

  return found
    .filter((entry) => driveItemFor(run, entry.item.id))
    .slice(0, MAX_MATCHES)
    .map((entry) => driveMatch(run, entry));
}

function openedFile(run: AgentRun, id: string) {
  const item = driveItemFor(run, id);

  if (item?.kind !== "file" || !item.revision) throw Error("Unknown file");
  run.shared.add(id);

  return item;
}

export function driveAttachments(run: AgentRun, id: string, args: ToolArgs) {
  openedFile(run, id);

  return command("list_attachments", {
    space: run.drive!.id,
    doc: id,
    offset: Number(args.offset ?? 0),
  });
}

export function driveRevision(run: AgentRun, id: string) {
  return openedFile(run, id).revision!;
}

export function readDriveFile(run: AgentRun, id: string, args: ToolArgs) {
  return readPassage(
    run.drive!.id,
    id,
    driveRevision(run, id),
    Number(args.offset ?? 0),
    true,
  );
}

export function driveCitation(
  run: AgentRun,
  id: string,
  hit: Omit<SearchHit, "doc" | "file">,
): SearchHit & { space: string } {
  return {
    ...hit,
    doc: id,
    file: driveRevision(run, id),
    space: run.drive!.id,
  };
}

function sameName(page: { title: string }, name: string) {
  return page.title.toLocaleLowerCase() === name.toLocaleLowerCase();
}

function folderNamed(run: AgentRun, parent: string | null, name: string) {
  const drive = run.drive!;
  const found = childPages(drive, parent).find(
    (page) => page.kind === "folder" && sameName(page, name),
  );

  if (found && run.excluded(found.id)) throw Error("Unknown Drive folder");

  return found?.id;
}

interface FolderPlace {
  parent: string | null;
  missing: string[];
}

function folderNames(path: string) {
  const names = path
    .split("/")
    .map((part) => part.trim())
    .filter(Boolean)
    .map(driveName);

  if (!names.length || names.length > MAX_FOLDER_DEPTH)
    throw Error("Invalid folder path");

  return names;
}

function placeAt(run: AgentRun, path: string): FolderPlace {
  const names = folderNames(path);
  let parent: string | null = null;

  for (const [index, name] of names.entries()) {
    const found = folderNamed(run, parent, name);

    if (!found) return { parent, missing: names.slice(index) };
    parent = found;
  }

  return { parent, missing: [] };
}

function targetPlace(run: AgentRun, args: ToolArgs): FolderPlace | undefined {
  if (args.folder !== undefined)
    return placeAt(run, textArg(args.folder, FOLDER_PATH));
  if (args.parent === undefined) return undefined;

  return { parent: chosenFolder(run, args.parent), missing: [] };
}

function createdFolder(drive: Notebook, { parent, missing }: FolderPlace) {
  return missing.reduce<string | null>(
    (folder, name) => createFolder(drive, name, folder).id,
    parent,
  );
}

function placeOf(run: AgentRun, id: string) {
  const drive = run.drive!;
  const page = drive.pages.get(id);

  return page
    ? drivePlace(drive, treeParent(drive.pages, page), DRIVE_TITLE)
    : "";
}

async function moved(run: AgentRun, item: DriveItem, args: ToolArgs) {
  const drive = run.drive!;
  const place = targetPlace(run, args);

  if (place && !mayMove(drive.pages, item.id, place.parent))
    throw Error("Invalid parent");
  run.recordDriveChange(item.id);
  if (place) await moveAll(drive, [item.id], createdFolder(drive, place));
  if (args.title)
    await renameItem(drive, item.id, textArg(args.title, NAME_LENGTH));
  await drive.flush();

  return {
    id: item.id,
    title: drive.pages.get(item.id)?.title,
    place: placeOf(run, item.id),
  };
}

async function trashed(run: AgentRun, item: DriveItem) {
  const drive = run.drive!;

  await drive.pages.whole();
  if (drive.branch(item.id).some((id) => run.excluded(id)))
    throw Error(HOLDS_LOCKED_PAGES);
  run.recordDriveChange(item.id);
  await drive.trashBranch(item.id, Date.now());
  await drive.flush();

  return { id: item.id, trashed: true };
}

function wantedPlace(run: AgentRun, args: ToolArgs) {
  if (args.folder !== undefined) return textArg(args.folder, FOLDER_PATH);
  if (args.parent === undefined) return "";

  return drivePlace(run.drive!, chosenFolder(run, args.parent), DRIVE_TITLE);
}

function approved(run: AgentRun, item: DriveItem, args: ToolArgs) {
  const where = wantedPlace(run, args);
  const to = where ? " → " + where : "";
  const named = args.title ? " → " + textArg(args.title, NAME_LENGTH) : "";
  const title = DRIVE_TITLE + ": " + shortened(item.name) + to + named;

  return run.ask("move_page · " + title + "?", undefined, {
    tool: "move_page",
    title,
    count: 0,
  });
}

export async function driveWrite(run: AgentRun, name: string, args: ToolArgs) {
  const id = textArg(args.id, ID_LENGTH);
  const item = driveItemFor(run, id);

  if (!item) throw Error("Unknown page");
  if (isFixedDriveFolder(run.drive!, item.id))
    throw Error("This Drive folder is fixed and cannot be changed");
  if (name === "archive_page") return trashed(run, item);
  if (name !== "move_page")
    throw Error("Drive items can only be moved, renamed or moved to the trash");
  if (run.mode !== "auto" && !(await approved(run, item, args)))
    return { declined: true };

  return moved(run, item, args);
}

export async function undoDriveChange(
  id: string,
  before: { title: string; parent: string | null; archived: number | null },
) {
  const drive = await existingDrive();
  const page = drive?.pages.get(id);

  if (!drive || !page || !driveItem(page)) throw Error("Drive unavailable");
  const reachable = mayMove(drive.pages, id, before.parent);

  if (Boolean(page.archived) !== Boolean(before.archived))
    await drive.trashBranch(id, before.archived);
  await drive.change(id, {
    title: driveName(before.title),
    archived: before.archived,
    parent: reachable ? before.parent : page.parent,
  });
  await drive.flush();
}
