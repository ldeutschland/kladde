import type { Layout } from "./driveLayout";

export interface GroupHead {
  key: string;
  label: string;
  count: number;
}

export interface Section {
  head: GroupHead | null;
  count: number;
}

export type EntryRow =
  | { kind: "head"; head: GroupHead }
  | { kind: "items"; start: number; end: number };

export interface RowSizes {
  item: number;
  head: number;
  gap: number;
}

export interface RowSpan {
  first: number;
  last: number;
}

const OVERSCAN_ROWS = 8;
const STEPS = new Map<string, 1 | -1>([
  ["ArrowDown", 1],
  ["ArrowUp", -1],
]);
const SIDEWAYS = new Map<string, 1 | -1>([
  ["ArrowRight", 1],
  ["ArrowLeft", -1],
]);

export function entryRows(sections: Section[], columns: number): EntryRow[] {
  const width = Math.max(1, columns);
  const rows: EntryRow[] = [];
  let start = 0;

  for (const { head, count } of sections) {
    if (head) rows.push({ kind: "head", head });
    for (let at = 0; at < count; at += width)
      rows.push({
        kind: "items",
        start: start + at,
        end: start + Math.min(count, at + width),
      });
    start += count;
  }

  return rows;
}

export function rowOffsets(rows: EntryRow[], sizes: RowSizes) {
  const offsets = [0];

  for (const row of rows) {
    const height = row.kind === "head" ? sizes.head : sizes.item;

    offsets.push(offsets[offsets.length - 1] + height + sizes.gap);
  }

  return offsets;
}

function rowAt(offsets: number[], position: number) {
  let low = 0;
  let high = offsets.length - 2;

  while (low < high) {
    const middle = Math.ceil((low + high) / 2);

    if (offsets[middle] <= position) low = middle;
    else high = middle - 1;
  }

  return Math.max(0, low);
}

export function visibleSpan(
  offsets: number[],
  top: number,
  height: number,
): RowSpan {
  const rows = offsets.length - 1;

  if (rows <= 0) return { first: 0, last: 0 };
  const first = Math.max(0, rowAt(offsets, top) - OVERSCAN_ROWS);
  const last = Math.min(rows, rowAt(offsets, top + height) + 1 + OVERSCAN_ROWS);

  return { first: Math.min(first, last), last };
}

export function rowsInList(span: RowSpan, rows: number): RowSpan {
  const first = Math.max(0, Math.min(span.first, rows - OVERSCAN_ROWS));

  return { first, last: Math.min(rows, Math.max(span.last, first + 1)) };
}

export function rowOfEntry(rows: EntryRow[], index: number) {
  return rows.findIndex(
    (row) => row.kind === "items" && index >= row.start && index < row.end,
  );
}

function itemRowFrom(rows: EntryRow[], from: number, step: 1 | -1) {
  for (let at = from + step; at >= 0 && at < rows.length; at += step) {
    if (rows[at].kind === "items") return at;
  }

  return -1;
}

function entryCount(rows: EntryRow[]) {
  return rows.reduce(
    (count, row) => (row.kind === "items" ? Math.max(count, row.end) : count),
    0,
  );
}

function sideways(index: number, step: 1 | -1, count: number) {
  return Math.min(count - 1, Math.max(0, index + step));
}

function vertically(rows: EntryRow[], index: number, step: 1 | -1) {
  const from = rowOfEntry(rows, index);
  const current = rows[from];
  const target = rows[itemRowFrom(rows, from, step)];

  if (current?.kind !== "items" || target?.kind !== "items") return index;

  return Math.min(target.start + index - current.start, target.end - 1);
}

export function steppedIn(
  rows: EntryRow[],
  index: number,
  key: string,
  layout: Layout,
): number | null {
  const count = entryCount(rows);
  const vertical = STEPS.get(key);
  const across = layout === "grid" ? SIDEWAYS.get(key) : undefined;

  if ((!vertical && !across) || !count) return null;
  if (index < 0) return 0;
  if (across) return sideways(index, across, count);

  return vertically(rows, index, vertical ?? 1);
}
