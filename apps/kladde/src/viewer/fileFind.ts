import { foundBoxes, type FoundBox, type PageMarks } from "./foundMarks";

export interface FileMatch {
  page: number;
  boxes: FoundBox[];
}

export const MAX_MATCHES = 1000;
const MAX_PAGE = 100_000;

function isPage(value: unknown): value is number {
  return (
    Number.isSafeInteger(value) &&
    Number(value) >= 0 &&
    Number(value) < MAX_PAGE
  );
}

function fileMatch(value: unknown): FileMatch[] {
  if (!value || typeof value !== "object") return [];
  const { page, boxes } = value as { page?: unknown; boxes?: unknown };

  return isPage(page) ? [{ page, boxes: foundBoxes(boxes) }] : [];
}

export function fileMatches(value: unknown): FileMatch[] {
  if (!Array.isArray(value)) return [];

  return value.slice(0, MAX_MATCHES).flatMap(fileMatch);
}

export function firstFrom(matches: FileMatch[], page: number) {
  return Math.max(
    matches.findIndex((match) => match.page >= page),
    0,
  );
}

export function pageMarks(matches: FileMatch[], current: number) {
  const marks = new Map<number, PageMarks>();

  matches.forEach((match, index) => {
    const page = marks.get(match.page) ?? { boxes: [], current: [] };

    if (index === current) page.current.push(...match.boxes);
    else page.boxes.push(...match.boxes);
    marks.set(match.page, page);
  });

  return marks;
}

export interface FoundPages {
  matches: FileMatch[];
  next: number;
  pages: number;
}

export type AskPages = (first: number, end: number) => Promise<unknown>;

export interface Gathered {
  before: FileMatch[];
  after: FileMatch[];
  chosen: number | null;
}

export const ALL_PAGES = MAX_PAGE;
export const NOTHING_GATHERED: Gathered = {
  before: [],
  after: [],
  chosen: null,
};
const NOTHING_FOUND: FoundPages = { matches: [], next: 0, pages: 0 };

function isCount(value: unknown): value is number {
  return (
    Number.isSafeInteger(value) &&
    Number(value) >= 0 &&
    Number(value) <= MAX_PAGE
  );
}

export function foundPages(value: unknown): FoundPages {
  if (!value || typeof value !== "object") return NOTHING_FOUND;
  const { matches, next, pages } = value as Partial<
    Record<keyof FoundPages, unknown>
  >;

  if (!isCount(next) || !isCount(pages)) return NOTHING_FOUND;

  return { matches: fileMatches(matches), next, pages };
}

export async function searchRange(
  ask: AskPages,
  first: number,
  end: number,
  keep: (matches: FileMatch[]) => boolean,
) {
  let next = first;
  let last = end;

  while (next < last) {
    const found = foundPages(await ask(next, last));

    if (!keep(found.matches)) return false;
    if (found.next <= next) return true;
    next = found.next;
    last = Math.min(last, found.pages);
  }

  return true;
}

export function gathered<G extends Gathered>(
  found: G,
  matches: FileMatch[],
  earlier: boolean,
): G {
  const room = MAX_MATCHES - found.before.length - found.after.length;
  const added = matches.slice(0, Math.max(0, room));

  if (!added.length) return found;
  if (!earlier) return { ...found, after: [...found.after, ...added] };
  const chosen = found.chosen === null ? null : found.chosen + added.length;

  return { ...found, before: [...found.before, ...added], chosen };
}

export function currentMatch({ before, after, chosen }: Gathered) {
  if (chosen !== null) return chosen;

  return after.length ? before.length : 0;
}
