import { statusFromDrive, type SyncStatus } from "../sync/sync";

export interface DriveSyncReport {
  space: string | null;
  syncing: boolean;
  stopped: string | null;
  waiting: number;
  at: number | null;
  pulled: number;
  pulling: number;
}

export const NO_DRIVE_SYNC: DriveSyncReport = {
  space: null,
  syncing: false,
  stopped: null,
  waiting: 0,
  at: null,
  pulled: 0,
  pulling: 0,
};

export const BULK_PULLS = 25;

const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const CODE = /^[a-z_]{1,40}$/;

function count(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

function checkedProgress(raw: Record<string, unknown>) {
  const pulled = count(raw.pulled ?? 0);
  const pulling = count(raw.pulling ?? 0);

  return pulled === null || pulling === null ? null : { pulled, pulling };
}

export function checkedDriveSync(value: unknown): DriveSyncReport {
  if (!value || typeof value !== "object") return NO_DRIVE_SYNC;
  const raw = value as Record<string, unknown>;
  const { space, syncing, stopped, waiting, at } = raw;
  const pending = count(waiting);
  const synced = at === null ? null : count(at);
  const progress = checkedProgress(raw);

  if (space !== null && (typeof space !== "string" || !ID.test(space)))
    return NO_DRIVE_SYNC;
  if (typeof syncing !== "boolean" || pending === null) return NO_DRIVE_SYNC;
  if (stopped !== null && (typeof stopped !== "string" || !CODE.test(stopped)))
    return NO_DRIVE_SYNC;
  if ((at !== null && synced === null) || !progress) return NO_DRIVE_SYNC;

  return { space, syncing, stopped, waiting: pending, at: synced, ...progress };
}

export function bulkSyncing(report: DriveSyncReport, drive: string) {
  return (
    report.space === drive && report.syncing && report.pulling >= BULK_PULLS
  );
}

export function pulledShare(report: DriveSyncReport) {
  if (!report.syncing || !report.pulling) return null;

  return Math.min(1, report.pulled / report.pulling);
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
