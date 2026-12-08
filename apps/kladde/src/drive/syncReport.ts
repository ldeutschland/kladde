import { statusFromDrive, type SyncStatus } from "../sync/sync";

export interface DriveSyncReport {
  space: string | null;
  syncing: boolean;
  stopped: string | null;
  waiting: number;
  at: number | null;
}

export const NO_DRIVE_SYNC: DriveSyncReport = {
  space: null,
  syncing: false,
  stopped: null,
  waiting: 0,
  at: null,
};

const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const CODE = /^[a-z_]{1,40}$/;

function count(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

export function checkedDriveSync(value: unknown): DriveSyncReport {
  if (!value || typeof value !== "object") return NO_DRIVE_SYNC;
  const { space, syncing, stopped, waiting, at } = value as Record<
    string,
    unknown
  >;
  const pending = count(waiting);
  const synced = at === null ? null : count(at);

  if (space !== null && (typeof space !== "string" || !ID.test(space)))
    return NO_DRIVE_SYNC;
  if (typeof syncing !== "boolean" || pending === null) return NO_DRIVE_SYNC;
  if (stopped !== null && (typeof stopped !== "string" || !CODE.test(stopped)))
    return NO_DRIVE_SYNC;
  if (at !== null && synced === null) return NO_DRIVE_SYNC;

  return { space, syncing, stopped, waiting: pending, at: synced };
}

export function driveStatus(
  report: DriveSyncReport,
  drive: string,
): SyncStatus | null {
  if (report.space !== drive) return null;

  return statusFromDrive(
    report.syncing,
    report.stopped,
    report.waiting,
    report.at,
  );
}
