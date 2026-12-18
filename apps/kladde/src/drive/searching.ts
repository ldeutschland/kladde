import { FILE_ID } from "../files/attachments";
import { clippedText } from "../notebook/clippedText";
import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { driveItem, drivePlace, isInTrash, type DriveItem } from "./drive";

export const FAMILIES = [
  "image",
  "pdf",
  "document",
  "spreadsheet",
  "presentation",
  "audio",
  "video",
  "text",
  "archive",
  "folder",
] as const;
export const DATE_RANGES = ["today", "week", "month", "year"] as const;
export const SIZE_RANGES = ["small", "medium", "large"] as const;

export type Family = (typeof FAMILIES)[number];
export type DateRange = (typeof DATE_RANGES)[number];
export type SizeRange = (typeof SIZE_RANGES)[number];

export interface DriveFilters {
  families: Family[];
  date: DateRange | null;
  size: SizeRange | null;
  everywhere: boolean;
}

export interface DriveHit {
  doc: string;
  file: string | null;
  name: string;
  snippet: string;
  offset: number;
  page: number;
  matched: string;
  label: boolean;
}

export interface DriveFound {
  item: DriveItem;
  hit: DriveHit;
  place: string;
}

export interface DriveResults {
  found: DriveFound[];
  pending: number;
  more: boolean;
}

export const NO_FILTERS: DriveFilters = {
  families: [],
  date: null,
  size: null,
  everywhere: false,
};
export const PAGE_SIZE = 50;

const MEGABYTE = 1_000_000;
const DAY_MS = 86_400_000;
const WEEK_DAYS = 7;
const MONTH_DAYS = 30;
const MAX_QUERY_CHARS = 256;
const MAX_HITS = 200;
const MAX_NAME_CHARS = 255;
const MAX_SNIPPET_CHARS = 400;
const MAX_MATCHED_CHARS = 160;
const MAX_OFFSET = 8_388_608;
const MAX_PAGE = 1_048_576;
const MAX_PENDING = 10_000_000;

export function isFiltering(filters: DriveFilters) {
  return filters.families.length > 0 || !!filters.date || !!filters.size;
}

export function sinceOf(date: DateRange | null, now: Date) {
  if (!date) return null;
  if (date === "today")
    return new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  if (date === "year") return new Date(now.getFullYear(), 0, 1).getTime();

  return now.getTime() - (date === "week" ? WEEK_DAYS : MONTH_DAYS) * DAY_MS;
}

export function sizeBounds(size: SizeRange | null) {
  if (size === "small") return { min: null, max: MEGABYTE };
  if (size === "medium") return { min: MEGABYTE, max: 100 * MEGABYTE };
  if (size === "large") return { min: 100 * MEGABYTE, max: null };

  return { min: null, max: null };
}

export function filterArgs(
  filters: DriveFilters,
  folder: string | null,
  now: Date,
) {
  return {
    folder: filters.everywhere ? null : folder,
    families: filters.families.filter((family) => FAMILIES.includes(family)),
    since: sinceOf(filters.date, now),
    ...sizeBounds(filters.size),
  };
}

function boundedText(value: unknown, limit: number) {
  return typeof value === "string" && [...value].length <= limit;
}

function boundedInteger(value: unknown, limit: number) {
  return (
    Number.isSafeInteger(value) && Number(value) >= 0 && Number(value) < limit
  );
}

function checkedHit(value: unknown): DriveHit | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const valid =
    typeof raw.doc === "string" &&
    FILE_ID.test(raw.doc) &&
    (raw.file === null ||
      (typeof raw.file === "string" && FILE_ID.test(raw.file))) &&
    boundedText(raw.name, MAX_NAME_CHARS) &&
    boundedText(raw.snippet, MAX_SNIPPET_CHARS) &&
    boundedText(raw.matched, MAX_MATCHED_CHARS) &&
    boundedInteger(raw.offset, MAX_OFFSET + 1) &&
    boundedInteger(raw.page, MAX_PAGE) &&
    typeof raw.label === "boolean";

  if (!valid) return null;

  return {
    doc: raw.doc as string,
    file: raw.file as string | null,
    name: raw.name as string,
    snippet: raw.snippet as string,
    offset: raw.offset as number,
    page: raw.page as number,
    matched: raw.matched as string,
    label: raw.label as boolean,
  };
}

export function checkedResults(value: unknown) {
  if (!value || typeof value !== "object") return null;
  const { hits, pending } = value as Record<string, unknown>;

  if (!Array.isArray(hits) || hits.length > MAX_HITS) return null;
  if (!boundedInteger(pending, MAX_PENDING)) return null;
  const checked = hits.map(checkedHit);

  if (checked.some((hit) => hit === null)) return null;

  return { hits: checked as DriveHit[], pending: pending as number };
}

export function foundIn(drive: Notebook, hits: DriveHit[], root: string) {
  return hits.flatMap((hit) => {
    const page = drive.pages.get(hit.doc);
    const item = page && driveItem(page);

    if (!item || isInTrash(drive, item)) return [];

    return [{ item, hit, place: drivePlace(drive, item.parent, root) }];
  });
}

export async function searchDrive(
  drive: Notebook,
  query: string,
  filters: DriveFilters,
  folder: string | null,
  offset: number,
  root: string,
): Promise<DriveResults> {
  const answer = await command<unknown>("drive_search", {
    space: drive.id,
    query: clippedText(query, MAX_QUERY_CHARS),
    filter: filterArgs(filters, folder, new Date()),
    offset,
  });
  const checked = checkedResults(answer);

  if (!checked) throw Error("Invalid search results");

  return {
    found: foundIn(drive, checked.hits, root),
    pending: checked.pending,
    more: checked.hits.length === PAGE_SIZE,
  };
}

export type TextState = "found" | "none" | "reading" | "waiting";

export interface Recognition {
  text: TextState;
  labels: string[];
}

const TEXT_STATES: Record<string, TextState> = {
  ready: "found",
  partial: "found",
  unsupported: "none",
  unreadable: "none",
  pending: "reading",
  remote: "waiting",
};
const MAX_LABELS = 32;
const MAX_LABEL_CHARS = 64;
const MAX_LISTED = 50;
const HIDDEN_CHARS = /[\p{Cc}\p{Cf}]/u;

function checkedLabels(value: unknown) {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > MAX_LABELS) return null;
  const valid = value.every(
    (label) =>
      boundedText(label, MAX_LABEL_CHARS) &&
      (label as string).trim() !== "" &&
      !HIDDEN_CHARS.test(label as string),
  );

  return valid ? (value as string[]) : null;
}

export function recognitionOf(value: unknown): Recognition | null {
  if (!Array.isArray(value) || value.length > MAX_LISTED) return null;
  const [first] = value as unknown[];

  if (!first || typeof first !== "object") return null;
  const { status, labels } = first as Record<string, unknown>;
  const text = typeof status === "string" ? TEXT_STATES[status] : undefined;
  const checked = checkedLabels(labels);

  if (!text || !checked) return null;

  return { text, labels: checked };
}

export async function recognized(drive: Notebook, item: DriveItem) {
  const listed = await command<unknown>("list_attachments", {
    space: drive.id,
    doc: item.id,
    offset: 0,
  });

  return recognitionOf(listed);
}

const FUSION_RANK = 60;

export function fusedFound(lists: DriveFound[][]) {
  const scores = new Map<string, { found: DriveFound; score: number }>();

  for (const list of lists)
    list.forEach((found, rank) => {
      const known = scores.get(found.item.id) ?? { found, score: 0 };

      known.score += 1 / (FUSION_RANK + rank);
      scores.set(found.item.id, known);
    });

  return [...scores.values()]
    .sort((a, b) => b.score - a.score)
    .map((entry) => entry.found);
}

export function meaningFound(drive: Notebook, value: unknown, root: string) {
  if (!Array.isArray(value)) return [];
  const hits = value.map((hit) => ({
    file: null,
    page: 0,
    matched: "",
    ...(hit && typeof hit === "object" ? hit : {}),
    label: false,
  }));
  const checked = checkedResults({ hits, pending: 0 });

  return checked ? foundIn(drive, checked.hits, root) : [];
}
