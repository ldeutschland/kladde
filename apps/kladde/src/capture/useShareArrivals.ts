import { useEffect, useRef } from "react";
import { command } from "../platform/native";
import { openPage } from "../appShortcuts/useWorkspaceShortcuts";
import { driveSwitchedOff } from "../drive/drive";
import { driveStep } from "../drive/driveSteps";
import {
  MAX_SHARED,
  checkedSharedItems,
  type SharedDriveItem,
} from "../drive/sharedDrive";
import { openedDrive } from "../drive/useDrive";
import type { WorkspaceModel } from "../workspace/useWorkspaceModel";
import {
  batches,
  fileBatch,
  type Desk,
  type Filed,
  type RoutedItem,
} from "./shareArrivals";

const MAX_ROUNDS = 4;
const RETRY_MS = 30_000;
const UNSORTED = "unsorted";

let hinted = false;
let receiving: Promise<unknown> = Promise.resolve();

function routed(item: SharedDriveItem): RoutedItem {
  const share = item.share ?? {
    content: "file" as const,
    batch: UNSORTED,
    index: 0,
    title: item.name,
    place: { kind: "driveInbox" as const },
  };

  return { ...item, share };
}

async function receiveRound(desk: Desk, filed: Filed[]) {
  const items = checkedSharedItems(
    await command<unknown>("shared_drive_items"),
  );

  for (const batch of batches(items.map(routed))) {
    const result = await fileBatch(desk, batch).catch(() => null);

    if (result) filed.push(result);
  }

  return items.length === MAX_SHARED;
}

async function receive(desk: Desk) {
  const filed: Filed[] = [];

  for (let round = 0; round < MAX_ROUNDS; round += 1)
    if (!(await receiveRound(desk, filed))) break;

  return filed;
}

function receiveNext(desk: Desk) {
  const next = receiving.then(() => receive(desk));

  receiving = next.catch(() => undefined);

  return next;
}

function openFiled(model: WorkspaceModel, filed: Filed) {
  if (filed.kind !== "folder")
    return openPage(model, { space: filed.space, id: filed.id });
  const folder = filed.id === filed.space ? null : filed.id;

  return model.navigation.open(driveStep(folder));
}

function announce(model: WorkspaceModel, filed: Filed[]) {
  const { t, toasts } = model;
  const total = filed.reduce((sum, one) => sum + one.count, 0);

  if (filed.length > 1)
    return toasts.notify(
      t("sharedFiledSeveral").replace("{count}", String(total)),
    );
  const [one] = filed;
  const text = (one.count > 1 ? t("sharedFiledMany") : t("sharedFiled"))
    .replace("{count}", String(one.count))
    .replace("{place}", one.place);

  toasts.setToast({ text, open: () => void openFiled(model, one) });
}

function hintDriveOff(model: WorkspaceModel) {
  if (hinted) return;
  hinted = true;
  model.toasts.notify(model.t("driveSharedWaiting"));
}

export function useShareArrivals(model: WorkspaceModel) {
  const { book, mobile, t } = model;
  const latest = useRef(model);

  latest.current = model;
  useEffect(() => {
    if (!mobile) return;
    const attempts = new Map<string, number>();
    let live = true;
    let running = false;
    let retry: ReturnType<typeof setTimeout> | undefined;
    const refresh = () => {
      if (running || document.hidden) return;
      running = true;
      const desk: Desk = {
        book,
        t,
        drive: openedDrive,
        driveOff: driveSwitchedOff,
        books: new Map(),
        attempts,
        driveWaiting: false,
        later: false,
      };

      void receiveNext(desk)
        .then((filed) => {
          if (!live) return;
          if (desk.driveWaiting) hintDriveOff(latest.current);
          if (filed.length) announce(latest.current, filed);
        })
        .catch(() => undefined)
        .finally(() => {
          running = false;
          clearTimeout(retry);
          if (live && desk.later) retry = setTimeout(refresh, RETRY_MS);
        });
    };

    refresh();
    document.addEventListener("visibilitychange", refresh);
    window.addEventListener("focus", refresh);

    return () => {
      live = false;
      clearTimeout(retry);
      document.removeEventListener("visibilitychange", refresh);
      window.removeEventListener("focus", refresh);
    };
  }, [book, mobile, t]);
}
