import type { Page } from "../notebook/notebook";

export const CENTERED = 50;
const TOP = 0;
const BOTTOM = 100;

export function coverPosition(page: Page) {
  const position = page.coverPosition;

  return typeof position === "number" &&
    Number.isFinite(position) &&
    position >= TOP &&
    position <= BOTTOM
    ? position
    : CENTERED;
}

export function hiddenHeight(image: HTMLImageElement) {
  const { naturalWidth, naturalHeight } = image;
  const shown = image.getBoundingClientRect();

  if (!naturalWidth || !naturalHeight) return 0;
  const scale = Math.max(
    shown.width / naturalWidth,
    shown.height / naturalHeight,
  );

  return Math.max(0, naturalHeight * scale - shown.height);
}

export function shiftedPosition(start: number, moved: number, hidden: number) {
  if (hidden <= 0) return start;

  return Math.min(BOTTOM, Math.max(TOP, start - (moved / hidden) * BOTTOM));
}
