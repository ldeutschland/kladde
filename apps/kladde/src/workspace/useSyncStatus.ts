import { useCallback, useEffect, useRef, useState } from "react";
import type { Notebook } from "../notebook/notebook";
import type { T } from "../locale/locale";
import {
  SYNC_OFF,
  withFiles,
  type SyncResult,
  type SyncStatus,
} from "../sync/sync";
import { startSyncLoop } from "../sync/syncLoop";
import { settleAiTree } from "../ai/aiPages";

function recoveredText(titles: string[], t: T) {
  return t("syncRecovered").replace(
    "{titles}",
    titles.map((title) => title || t("untitled")).join(", "),
  );
}

export function useSyncStatus(
  book: Notebook,
  t: T,
  notify: (text: string) => void,
  removed: (ids: string[]) => void,
  arrived: () => Promise<void>,
) {
  const [status, setStatus] = useState<SyncStatus>(SYNC_OFF),
    [slow, setSlow] = useState(false);
  const onRemoved = useRef(removed);
  const onArrived = useRef(arrived);

  onRemoved.current = removed;
  onArrived.current = arrived;
  const received = useCallback(
    (report: SyncResult) => {
      if (report.recovered.length) notify(recoveredText(report.recovered, t));
      if (report.changed.length) void settleAiTree(book, t).catch(() => {});
    },
    [book, t, notify],
  );

  useEffect(
    () =>
      startSyncLoop(book, {
        status: setStatus,
        slow: setSlow,
        result: (report) => {
          received(report);
          onRemoved.current(report.removed);
        },
        arrived: () => void onArrived.current().catch(() => {}),
      }),
    [book, received],
  );
  const seen = withFiles(status);
  const shown: SyncStatus = slow ? { ...seen, phase: "syncing" } : seen;

  return { seen, shown, setStatus, received };
}

export type Sync = ReturnType<typeof useSyncStatus>;
