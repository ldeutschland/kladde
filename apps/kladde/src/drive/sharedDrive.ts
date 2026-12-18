import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { FILE_ID } from "../files/attachments";
import { boundedTime, driveName, listRevision } from "./drive";
import { recordRevision, validType, type RevisionMeta } from "./revisions";
import { fixedDriveId } from "./fixedDriveFolders";
import { checkedSaved } from "./nativePicking";

export interface SharedDriveItem {
  id: string;
  name: string;
  type: string;
  size: number;
  modified: number;
}

const MAX_SHARED = 64;
const MAX_NAME = 255;
const UNREADABLE = "Shared file unreadable";

function count(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

function checkedItem(value: unknown): SharedDriveItem | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const size = count(raw.size);
  const modified = count(raw.modified);

  if (typeof raw.id !== "string" || !FILE_ID.test(raw.id)) return null;
  if (typeof raw.name !== "string" || !raw.name.trim()) return null;
  if ([...raw.name].length > MAX_NAME || typeof raw.type !== "string")
    return null;
  if (!size || modified === null) return null;

  return { id: raw.id, name: raw.name, type: raw.type, size, modified };
}

export function checkedSharedItems(value: unknown): SharedDriveItem[] {
  if (!Array.isArray(value)) return [];

  return value.slice(0, MAX_SHARED).flatMap((item) => checkedItem(item) ?? []);
}

export async function ensureInbox(drive: Notebook, name: string) {
  const id = fixedDriveId(drive.id, "inbox");

  if (!id) throw Error("Invalid Drive");
  const page = drive.pages.get(id);

  if (!page) drive.add(driveName(name), "folder", null, id);
  else if (page.archived) await drive.trashBranch(id, null);
  await drive.flush();

  return id;
}

function finish(id: string) {
  return command("finish_shared_drive_item", { id });
}

async function storeShared(
  drive: Notebook,
  item: SharedDriveItem,
  inbox: string,
) {
  const name = driveName(item.name);
  const known = drive.pages.get(item.id);
  const entry = known
    ? await drive.load(item.id)
    : drive.add(name, "file", inbox, item.id);

  await drive.flush();
  const saved = checkedSaved(
    await command<unknown>("drive_import_shared", {
      id: item.id,
      space: drive.id,
      doc: item.id,
    }),
  );

  if (!saved) throw Error(UNREADABLE);
  const meta: RevisionMeta = {
    name,
    type: validType(item.type) ? item.type : "",
    size: saved.size,
    modified: boundedTime(item.modified),
  };
  const revision = recordRevision(entry, saved, meta, null);

  listRevision(drive, entry, meta, revision.id);
  await drive.flush();
}

async function importOne(
  drive: Notebook,
  item: SharedDriveItem,
  inbox: string,
) {
  const known = drive.pages.get(item.id);

  if (known?.revision || known?.archived) {
    await finish(item.id);

    return false;
  }

  try {
    await storeShared(drive, item, inbox);
  } catch (error) {
    if (!String(error).includes(UNREADABLE)) throw error;
    await drive.trashBranch(item.id, Date.now()).catch(() => undefined);
    await finish(item.id);

    return false;
  }

  await finish(item.id);

  return true;
}

export async function importShared(
  drive: Notebook,
  items: SharedDriveItem[],
  inboxName: string,
) {
  if (!items.length) return 0;
  const inbox = await ensureInbox(drive, inboxName);
  let imported = 0;

  for (const item of items) {
    if (await importOne(drive, item, inbox)) imported += 1;
  }

  return imported;
}
