import type { Notebook } from "../notebook/notebook";

const SLOT_DIGITS = { inbox: "6" } as const;

export type DriveSlot = keyof typeof SLOT_DIGITS;

const SORTS_BEFORE_RANDOM_IDS = "0000000";
const FIRST_GROUP_LENGTH = 8;
const DRIVE_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export function fixedDriveId(drive: string, slot: DriveSlot) {
  if (!DRIVE_ID.test(drive)) return null;

  return (
    SORTS_BEFORE_RANDOM_IDS +
    SLOT_DIGITS[slot] +
    drive.slice(FIRST_GROUP_LENGTH)
  );
}

export function isFixedDriveFolder(drive: Pick<Notebook, "id">, id: unknown) {
  return typeof id === "string" && fixedDriveId(drive.id, "inbox") === id;
}
