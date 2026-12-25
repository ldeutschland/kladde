import { matchesRule, localDate } from "./rules";
import { compareValues, splitList } from "./compute";
import {
  MANUAL_ORDER,
  type Field,
  type Row,
  type Rule,
  type SortKey,
  type View,
} from "./types";

type PageTitle = (id: string) => string;

const TINT_LIMIT = 12;
const untitled: PageTitle = () => "";

function timestampOf(row: Row, field: Field | undefined) {
  if (field?.type === "created") return row.created;
  if (field?.type === "edited") return row.edited;

  return undefined;
}

function compareRows(
  a: Row,
  b: Row,
  key: SortKey,
  field: Field | undefined,
  collator: Intl.Collator,
  pageTitle: PageTitle,
) {
  const left = timestampOf(a, field),
    right = timestampOf(b, field);

  if (left !== undefined && right !== undefined) return left - right;

  return compareValues(
    cellText(a, key.field, field, pageTitle),
    cellText(b, key.field, field, pageTitle),
    field,
    collator,
  );
}

function linkedTitles(raw: string, pageTitle: PageTitle) {
  return splitList(raw).map(pageTitle).join("\n");
}

function cellText(
  row: Row,
  id: string,
  field: Field | undefined,
  pageTitle: PageTitle,
) {
  if (!id) return row.title;
  const raw = row.values[id] ?? "";

  return field?.type === "relation" ? linkedTitles(raw, pageTitle) : raw;
}

function sortsLast(
  row: Row,
  key: SortKey,
  field: Field | undefined,
  pageTitle: PageTitle,
) {
  if (field?.type === "checkbox" || timestampOf(row, field) !== undefined)
    return false;

  return cellText(row, key.field, field, pageTitle) === "";
}

function byCreation(a: Row, b: Row) {
  return (a.created ?? 0) - (b.created ?? 0);
}

function inManualOrder(rows: Row[], order: readonly unknown[]) {
  const rank = new Map<string, number>();

  order.forEach((id, index) => {
    if (typeof id === "string" && !rank.has(id)) rank.set(id, index);
  });

  const place = (row: Row) => rank.get(row.id) ?? Infinity;

  return rows.sort((a, b) => place(a) - place(b) || byCreation(a, b));
}

function bySortKeys(
  rows: Row[],
  view: View,
  byId: Map<string, Field>,
  pageTitle: PageTitle,
) {
  const sortKeys = [
    { field: view.sort, descending: view.descending },
    ...(view.thenSort ?? []),
  ];
  const collator = new Intl.Collator(undefined, { numeric: true });

  return rows.sort((a, b) => {
    for (const key of sortKeys) {
      const field = byId.get(key.field);
      const blank =
        Number(sortsLast(a, key, field, pageTitle)) -
        Number(sortsLast(b, key, field, pageTitle));

      if (blank) return blank;
      const diff = compareRows(a, b, key, field, collator, pageTitle);

      if (diff) return key.descending ? -diff : diff;
    }

    return byCreation(a, b);
  });
}

function searchableText(row: Row, field: Field, pageTitle: PageTitle) {
  if (field.type === "checkbox") return "";

  return cellText(row, field.id, field, pageTitle);
}

function foundBy(
  row: Row,
  term: string,
  schema: Field[],
  pageTitle: PageTitle,
) {
  const texts = schema.map((field) => searchableText(row, field, pageTitle));

  return [row.title, ...texts].some((text) =>
    text.toLocaleLowerCase().includes(term),
  );
}

export function usesLinkedTitles(view: View, query: string, schema: Field[]) {
  const sorted = [view.sort, ...(view.thenSort ?? []).map((key) => key.field)];
  const linked = schema.filter((field) => field.type === "relation");

  return linked.some((field) => !!query || sorted.includes(field.id));
}

export function selectRows(
  rows: Row[],
  view: View,
  query: string,
  schema: Field[],
  order: readonly unknown[] = [],
  pageTitle = untitled,
) {
  const today = localDate();
  const byId = new Map(schema.map((f) => [f.id, f]));
  const groups = [view, ...(view.groups ?? [])].filter((g) => g.filters.length);
  const term = query.toLocaleLowerCase();
  const visible = rows.filter((r) => {
    if (term && !foundBy(r, term, schema, pageTitle)) return false;

    const groupMatches = (g: { filters: Rule[]; match: string }) => {
      const check = (rule: Rule) =>
        matchesRule(r, rule, byId.get(rule.field), today);

      return g.match === "any" ? g.filters.some(check) : g.filters.every(check);
    };

    return (
      !groups.length ||
      (view.groupMatch === "any"
        ? groups.some(groupMatches)
        : groups.every(groupMatches))
    );
  });

  if (view.sort === MANUAL_ORDER) return inManualOrder(visible, order);

  return bySortKeys(visible, view, byId, pageTitle);
}
export function rowTint(
  row: Row,
  view: View,
  schema: { get: (id: string) => Field | undefined },
  today: string,
) {
  for (const tint of (view.tints ?? []).slice(0, TINT_LIMIT)) {
    if (!Array.isArray(tint?.filters) || !tint.filters.length) continue;
    const check = (rule: Rule) =>
      matchesRule(row, rule, schema.get(rule.field), today);
    const hit =
      tint.match === "any"
        ? tint.filters.some(check)
        : tint.filters.every(check);

    if (hit && Number.isInteger(tint.color)) return tint.color % 9;
  }

  return undefined;
}

export function summarize(rows: Row[], summary: NonNullable<View["summary"]>) {
  if (summary.calculation === "count") return rows.length;
  let total = 0,
    count = 0,
    min = Infinity,
    max = -Infinity;

  for (const row of rows) {
    const raw = row.values[summary.field];

    if (!raw?.trim()) continue;
    const value = Number(raw);

    if (!Number.isFinite(value)) continue;
    total += value;
    count++;
    min = Math.min(min, value);
    max = Math.max(max, value);
  }

  if (!count) return null;

  switch (summary.calculation) {
    case "sum":
      return total;
    case "average":
      return total / count;
    case "maximum":
      return max;
    case "minimum":
      return min;
    default:
      return null;
  }
}
