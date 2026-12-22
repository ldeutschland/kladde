import { useEffect, useState } from "react";
import { dialogOpen } from "../ui/openDialog";
import { bulkSyncing, pulledShare } from "./syncReport";
import { useApplyingRemote } from "./useDrive";
import { useDriveSyncReport } from "./useDriveSync";

const SETTLE_MS = 800;
const STALL_MS = 30_000;

type Phase = "open" | "blocked" | "stalled";

export interface BulkSync {
  blocked: boolean;
  share: number | null;
  pulled: number;
  pulling: number;
}

export function nextPhase(phase: Phase, bulk: boolean, syncing: boolean) {
  if (phase === "open" && bulk) return "blocked";
  if (phase === "stalled" && !syncing) return "open";

  return phase;
}

export function useBulkSync(drive: string): BulkSync {
  const report = useDriveSyncReport();
  const applying = useApplyingRemote();
  const [phase, setPhase] = useState<Phase>("open");
  const syncing = report.space === drive && report.syncing;
  const mayBlock = bulkSyncing(report, drive) && !dialogOpen();
  const next = nextPhase(phase, mayBlock, syncing);
  const busy = syncing || applying;

  if (next !== phase) setPhase(next);

  useEffect(() => {
    if (phase !== "blocked") return;
    const release = setTimeout(
      () => setPhase(busy ? "stalled" : "open"),
      busy ? STALL_MS : SETTLE_MS,
    );

    return () => clearTimeout(release);
  }, [phase, busy, report.pulled]);

  return {
    blocked: next === "blocked",
    share: pulledShare(report),
    pulled: Math.min(report.pulled, report.pulling),
    pulling: report.pulling,
  };
}
