const DANGLING_HALF = /[\uD800-\uDBFF]$/;

export function clippedText(text: string, limit: number) {
  return text.slice(0, limit).replace(DANGLING_HALF, "").toWellFormed();
}
