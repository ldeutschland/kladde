const REMOVED_MEANWHILE = "File removed meanwhile";

export function removedMeanwhile() {
  return Error(REMOVED_MEANWHILE);
}

export function wasRemovedMeanwhile(error: unknown) {
  return error instanceof Error && error.message === REMOVED_MEANWHILE;
}
