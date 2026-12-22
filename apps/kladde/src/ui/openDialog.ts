const OPEN_DIALOG = "[role='dialog']";

export function dialogOpen() {
  return !!document.querySelector(OPEN_DIALOG);
}
