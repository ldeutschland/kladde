import { FILE_ID } from "../files/attachments";

export const DRIVE_ROOT = "drive:";
export const DRIVE_TRASH = "drive:trash";
export const DRIVE_RECENT = "drive:recent";
export const DRIVE_OFFLINE = "drive:offline";
const PREFIX = "drive:";

export function isDriveStep(step: string | null | undefined): step is string {
  if (!step?.startsWith(PREFIX)) return false;
  const folder = step.slice(PREFIX.length);

  return (
    step === DRIVE_TRASH ||
    step === DRIVE_RECENT ||
    step === DRIVE_OFFLINE ||
    folder === "" ||
    FILE_ID.test(folder)
  );
}

export function driveStep(folder: string | null) {
  return PREFIX + (folder ?? "");
}

export function folderOf(step: string) {
  const folder = step.slice(PREFIX.length);

  return isDriveStep(step) && FILE_ID.test(folder) ? folder : null;
}

const revealers = new Set<() => void>();
let revealed: string | null = null;

export function revealInDrive(id: string) {
  revealed = FILE_ID.test(id) ? id : null;
  revealers.forEach((reveal) => reveal());
}

export function watchReveals(take: (id: string) => void) {
  const reveal = () => {
    const id = revealed;

    revealed = null;
    if (id) take(id);
  };

  reveal();
  revealers.add(reveal);

  return () => {
    revealers.delete(reveal);
  };
}
