import { FILE_ID } from "../files/attachments";

export const DRIVE_ROOT = "drive:";
export const DRIVE_TRASH = "drive:trash";
const PREFIX = "drive:";

export function isDriveStep(step: string | null | undefined): step is string {
  if (!step?.startsWith(PREFIX)) return false;
  const folder = step.slice(PREFIX.length);

  return step === DRIVE_TRASH || folder === "" || FILE_ID.test(folder);
}

export function driveStep(folder: string | null) {
  return PREFIX + (folder ?? "");
}

export function folderOf(step: string) {
  const folder = step.slice(PREFIX.length);

  return isDriveStep(step) && FILE_ID.test(folder) ? folder : null;
}
