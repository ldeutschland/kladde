import { useEffect } from "react";
import type { T } from "../locale/locale";
import { command } from "../platform/native";
import { checkedSharedItems, importShared } from "./sharedDrive";
import { driveSwitchedOff } from "./drive";
import { openedDrive } from "./useDrive";

let hinted = false;

async function receive(t: T, notify: (text: string) => void) {
  const items = checkedSharedItems(
    await command<unknown>("shared_drive_items"),
  );

  if (!items.length) return;

  if (await driveSwitchedOff()) {
    if (!hinted) notify(t("driveSharedWaiting"));
    hinted = true;

    return;
  }

  const count = await importShared(await openedDrive(), items, t("driveInbox"));

  if (count === 1) notify(t("driveSharedOne"));
  if (count > 1) notify(t("driveSharedMany").replace("{count}", String(count)));
}

export function useSharedDriveItems(
  mobile: boolean,
  t: T,
  notify: (text: string) => void,
) {
  useEffect(() => {
    if (!mobile) return;
    let live = true;
    let running = false;
    const refresh = () => {
      if (running || document.hidden) return;
      running = true;
      void receive(t, (text) => live && notify(text))
        .catch(() => undefined)
        .finally(() => {
          running = false;
        });
    };

    refresh();
    document.addEventListener("visibilitychange", refresh);
    window.addEventListener("focus", refresh);

    return () => {
      live = false;
      document.removeEventListener("visibilitychange", refresh);
      window.removeEventListener("focus", refresh);
    };
  }, [mobile, t, notify]);
}
