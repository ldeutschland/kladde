import type { T } from "../locale/locale";

export interface Indexing {
  files: number;
  meaning: number | null;
}

export const NOT_INDEXING: Indexing = { files: 0, meaning: null };

const PERCENT = 100;

function count(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : 0;
}

function meaningShare(value: unknown) {
  if (!value || typeof value !== "object") return null;
  const { done, total } = value as Record<string, unknown>;
  const all = count(total);

  return all ? Math.min(1, count(done) / all) : null;
}

export function checkedIndexing(value: unknown): Indexing {
  if (!value || typeof value !== "object") return NOT_INDEXING;
  const raw = value as Record<string, unknown>;

  return { files: count(raw.files), meaning: meaningShare(raw.meaning) };
}

export function sameIndexing(a: Indexing, b: Indexing) {
  return a.files === b.files && a.meaning === b.meaning;
}

function percentOf(share: number) {
  return String(Math.floor(share * PERCENT));
}

function filesText(files: number, t: T) {
  return files === 1
    ? t("transfersFileOne")
    : t("transfersFiles").replace("{count}", String(files));
}

export function indexingText(indexing: Indexing, t: T) {
  if (indexing.files)
    return t("driveIndexingShort").replace(
      "{what}",
      filesText(indexing.files, t),
    );
  if (indexing.meaning === null) return "";

  return t("driveIndexingPercent").replace(
    "{percent}",
    percentOf(indexing.meaning),
  );
}

function filesDetail(files: number, t: T) {
  if (!files) return [];
  if (files === 1) return [t("driveIndexingFileOne")];

  return [t("driveIndexingFiles").replace("{count}", String(files))];
}

function meaningDetail(meaning: number | null, t: T) {
  if (meaning === null) return [];

  return [t("driveIndexingMeaning").replace("{percent}", percentOf(meaning))];
}

export function indexingDetail(indexing: Indexing, t: T) {
  return [
    ...filesDetail(indexing.files, t),
    ...meaningDetail(indexing.meaning, t),
  ].join(" · ");
}
