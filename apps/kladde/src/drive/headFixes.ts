import { FILE_ID } from "../files/attachments";
import type { Notebook, Page } from "../notebook/notebook";
import { boundedTime, type DriveItem } from "./drive";
import { MAX_FILE_BYTES, MAX_REVISIONS, validType } from "./revisions";

const MAX_SHOWN = 5_000;

export interface CurrentView {
  id: string;
  type: string;
  size: number;
  modified: number;
  at: number;
}

export interface HeadView {
  doc: string;
  current: CurrentView | null;
  heads: number;
  known: boolean;
}

export function askedFiles(items: DriveItem[]) {
  return items
    .filter((item) => item.kind === "file")
    .map(({ id, revision }) => ({ doc: id, revision: revision ?? id }))
    .slice(0, MAX_SHOWN);
}

function count(value: unknown, limit: number) {
  return Number.isSafeInteger(value) &&
    (value as number) >= 0 &&
    (value as number) <= limit
    ? (value as number)
    : null;
}

function checkedCurrent(value: unknown): CurrentView | null | undefined {
  if (value === null) return null;
  if (!value || typeof value !== "object") return undefined;
  const raw = value as Record<string, unknown>;
  const size = count(raw.size, MAX_FILE_BYTES);

  if (typeof raw.id !== "string" || !FILE_ID.test(raw.id)) return undefined;
  if (!validType(raw.type) || size === null) return undefined;
  if (
    boundedTime(raw.at) !== raw.at ||
    boundedTime(raw.modified) !== raw.modified
  )
    return undefined;

  return {
    id: raw.id,
    type: raw.type,
    size,
    modified: raw.modified as number,
    at: raw.at as number,
  };
}

function checkedView(value: unknown, asked: ReadonlySet<string>) {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const current = checkedCurrent(raw.current);
  const heads = count(raw.heads, MAX_REVISIONS);

  if (typeof raw.doc !== "string" || !asked.has(raw.doc)) return null;
  if (current === undefined || heads === null || typeof raw.known !== "boolean")
    return null;

  return { doc: raw.doc, current, heads, known: raw.known };
}

export function checkedHeads(value: unknown, asked: ReadonlySet<string>) {
  if (!Array.isArray(value)) return [];

  return value
    .slice(0, MAX_SHOWN)
    .flatMap((item) => checkedView(item, asked) ?? []);
}

export function conflictsOf(views: HeadView[]) {
  return new Set(
    views.filter((view) => view.heads > 1).map((view) => view.doc),
  );
}

export function listingFix(page: Page, view: HeadView): Partial<Page> | null {
  const { current } = view;

  if (!current || page.revision === current.id) return null;
  if (page.revision && !view.known && current.at <= page.updated) return null;

  return {
    revision: current.id,
    size: current.size,
    type: current.type,
    modified: current.modified,
  };
}

export function applyFixes(drive: Notebook, views: HeadView[]) {
  let changed = false;

  for (const view of views) {
    const page = drive.pages.get(view.doc);
    const fix = page?.kind === "file" ? listingFix(page, view) : null;

    if (!page || !fix) continue;
    drive.pages.set(page.id, { ...page, ...fix });
    changed = true;
  }

  return changed;
}
