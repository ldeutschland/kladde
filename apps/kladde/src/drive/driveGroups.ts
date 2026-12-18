import type { T, Word } from "../locale/locale";
import type { DriveItem } from "./drive";
import { KINDS, KIND_GROUPS, kindOf } from "./driveKinds";
import type { GroupKey } from "./driveLayout";
import type { Section } from "./driveRows";
import { sinceOf, sizeBounds, type DriveFilters } from "./searching";

const DAY_MS = 86_400_000;
const WEEK_DAYS = 7;
const MONTH_DAYS = 30;

interface Grouped {
  items: DriveItem[];
  sections: Section[];
}

interface Bucket {
  key: string;
  label: string;
  rank: number;
}

const DAY_BUCKETS: [number, string, Word][] = [
  [0, "today", "driveGroupToday"],
  [1, "yesterday", "driveGroupYesterday"],
  [WEEK_DAYS - 1, "week", "driveGroupWeek"],
  [MONTH_DAYS - 1, "month", "driveGroupMonth"],
];

function startOfDay(time: number) {
  const day = new Date(time);

  day.setHours(0, 0, 0, 0);

  return day.getTime();
}

export function dateBucket(time: number, now: number, t: T): Bucket {
  const today = startOfDay(now);
  const days = Math.max(0, Math.floor((today - startOfDay(time)) / DAY_MS));
  const index = DAY_BUCKETS.findIndex(([within]) => days <= within);
  const thisYear = new Date(now).getFullYear();
  const year = new Date(time).getFullYear();

  if (index >= 0) {
    const [, key, word] = DAY_BUCKETS[index];

    return { key, label: t(word), rank: index };
  }

  if (year >= thisYear)
    return {
      key: "year",
      label: t("driveGroupYear"),
      rank: DAY_BUCKETS.length,
    };

  return {
    key: "y" + year,
    label: String(year),
    rank: DAY_BUCKETS.length + 1 + thisYear - year,
  };
}

function kindBucket(item: DriveItem, t: T): Bucket {
  const kind = kindOf(item);

  return { key: kind, label: t(KIND_GROUPS[kind]), rank: KINDS.indexOf(kind) };
}

function bucketOf(item: DriveItem, by: GroupKey, now: number, t: T) {
  return by === "date"
    ? dateBucket(item.modified, now, t)
    : kindBucket(item, t);
}

export function groupItems(
  items: DriveItem[],
  by: GroupKey,
  now: number,
  t: T,
): Grouped {
  if (by === "none")
    return { items, sections: [{ head: null, count: items.length }] };
  const buckets = new Map<string, { bucket: Bucket; items: DriveItem[] }>();

  for (const item of items) {
    const bucket = bucketOf(item, by, now, t);
    const known = buckets.get(bucket.key);

    if (known) known.items.push(item);
    else buckets.set(bucket.key, { bucket, items: [item] });
  }

  const ordered = [...buckets.values()].sort(
    (a, b) => a.bucket.rank - b.bucket.rank,
  );

  return {
    items: ordered.flatMap((group) => group.items),
    sections: ordered.map(({ bucket, items: inside }) => ({
      head: { key: bucket.key, label: bucket.label, count: inside.length },
      count: inside.length,
    })),
  };
}

function fitsSize(item: DriveItem, filters: DriveFilters) {
  if (!filters.size) return true;
  if (item.kind !== "file") return false;
  const { min, max } = sizeBounds(filters.size);

  return (
    (min === null || item.size >= min) && (max === null || item.size < max)
  );
}

export function matchesFilters(
  item: DriveItem,
  filters: DriveFilters,
  now: Date,
) {
  const families: string[] = filters.families;
  const since = sinceOf(filters.date, now);

  if (families.length && !families.includes(kindOf(item))) return false;
  if (since !== null && item.modified < since) return false;

  return fitsSize(item, filters);
}
