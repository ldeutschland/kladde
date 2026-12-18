import { AlertTriangle, Cloud, CloudOff, RefreshCw } from "lucide-react";
import type { T } from "../locale/locale";
import { syncDetails, syncLabel, type SyncStatus } from "../sync/sync";
import type { Guard } from "./guard";
import { syncDriveNow, useDriveSync } from "./useDriveSync";

interface BadgeProps {
  drive: string;
  t: T;
  guard: Guard;
}

const PROBLEMS = new Set<SyncStatus["phase"]>(["auth", "outdated", "error"]);

function described(status: SyncStatus | null, t: T) {
  const lines = status ? syncDetails(status, t, () => "") : [];
  const headline =
    !status || status.phase === "synced"
      ? t("driveSynced")
      : syncLabel(status, t);

  return [headline, ...lines].join("\n");
}

function waitingText(waiting: number, t: T) {
  if (waiting === 1) return t("driveSyncWaitingOne");

  return t("driveSyncWaiting").replace("{n}", String(waiting));
}

function PhaseIcon({ phase }: { phase: SyncStatus["phase"] }) {
  if (phase === "syncing") return <RefreshCw className="spin" />;
  if (phase === "offline") return <CloudOff />;

  return <Cloud />;
}

export function DriveSyncIcon({ drive, t, guard }: BadgeProps) {
  const status = useDriveSync(drive);
  const phase = status?.phase ?? "synced";
  const title = described(status, t);

  if (status && PROBLEMS.has(phase))
    return (
      <button
        className="drivesync"
        data-problem
        title={title + "\n" + t("retry")}
        onClick={() => guard(() => syncDriveNow(drive))}
      >
        <AlertTriangle />
        {syncLabel(status, t)}
      </button>
    );

  return (
    <span
      className="drivesync"
      role="img"
      data-phase={phase}
      aria-label={title}
      title={title}
    >
      <PhaseIcon phase={phase} />
      {phase === "offline" && !!status?.waiting && (
        <small>{status.waiting}</small>
      )}
    </span>
  );
}

export function DriveSyncNote({ drive, t, guard }: BadgeProps) {
  const status = useDriveSync(drive);

  if (!status || status.phase === "synced") return null;
  const waiting = status.waiting ? " · " + waitingText(status.waiting, t) : "";
  const text = syncLabel(status, t) + waiting;

  if (PROBLEMS.has(status.phase))
    return (
      <button
        className="drivesyncnote"
        data-problem
        title={described(status, t)}
        onClick={() => guard(() => syncDriveNow(drive))}
      >
        <AlertTriangle aria-hidden="true" />
        {text} · {t("retry")}
      </button>
    );

  return (
    <span className="drivesyncnote" role="status" title={described(status, t)}>
      <PhaseIcon phase={status.phase} />
      {text}
    </span>
  );
}
