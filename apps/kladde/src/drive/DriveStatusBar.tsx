import type { T } from "../locale/locale";
import type { DriveItem } from "./drive";
import { formatBytes } from "./driveFormat";
import { shownBytes, type Listing } from "./driveListing";

function countText(count: number, t: T) {
  return count === 1
    ? t("driveItemCountOne")
    : t("driveItemCount").replace("{count}", String(count));
}

function foldersText(items: DriveItem[], t: T) {
  const folders = items.filter((item) => item.kind === "folder").length;

  if (!folders) return [];
  if (folders === 1) return [t("driveFolderCountOne")];

  return [t("driveFolderCount").replace("{count}", String(folders))];
}

function sizeText(items: DriveItem[], lang: string) {
  const bytes = shownBytes(items);

  return bytes ? [formatBytes(bytes, lang)] : [];
}

function listedText(listing: Listing, t: T) {
  if (listing.items.length === listing.total)
    return countText(listing.total, t);

  return t("driveShownOf")
    .replace("{shown}", String(listing.items.length))
    .replace("{total}", String(listing.total));
}

function statusText(listing: Listing, chosen: DriveItem[], t: T, lang: string) {
  if (chosen.length)
    return [
      t("driveSelected").replace("{count}", String(chosen.length)),
      ...sizeText(chosen, lang),
    ].join(" · ");

  return [
    listedText(listing, t),
    ...foldersText(listing.items, t),
    ...sizeText(listing.items, lang),
  ].join(" · ");
}

export function DriveStatusBar({
  listing,
  chosen,
  resetFilters,
  t,
  lang,
}: {
  listing: Listing;
  chosen: DriveItem[];
  resetFilters: (() => void) | null;
  t: T;
  lang: string;
}) {
  return (
    <footer className="drivestatusbar">
      <span>{statusText(listing, chosen, t, lang)}</span>
      {resetFilters && (
        <button onClick={resetFilters}>{t("driveResetFilters")}</button>
      )}
    </footer>
  );
}
