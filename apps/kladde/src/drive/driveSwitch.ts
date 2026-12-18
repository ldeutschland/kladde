import type { T, Word } from "../locale/locale";
import { command } from "../platform/native";

const REFUSALS: [string, Word][] = [
  ["Drive not synced", "driveOffNotSynced"],
  ["Drive uploads waiting", "driveOffWaiting"],
  ["Drive has unsynced changes", "driveOffUnsynced"],
];

export function switchProblem(error: unknown, t: T) {
  const text = String(error);
  const known = REFUSALS.find(([reason]) => text.includes(reason));

  return known ? t(known[1]) : t("driveSwitchFailed");
}

export async function switchDrive(enabled: boolean) {
  await command("drive_switch", { enabled });
  location.reload();
}
