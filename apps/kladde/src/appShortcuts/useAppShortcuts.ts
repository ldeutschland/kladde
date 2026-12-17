import { useEffect, useRef } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { command } from "../platform/native";
import { INVALID, NOT_FOUND, type PageRef } from "./shortcutPages";

const REQUESTED = "app-shortcut";
const FAILED = "failed";

export const NOT_READY = "notReady";
const KNOWN_ERRORS = [NOT_FOUND, NOT_READY, INVALID];

export type ShortcutAction =
  | { action: "quickNote"; text: string; space: string | null }
  | { action: "createPage"; title: string; text: string; space: string | null }
  | { action: "append"; page: PageRef; text: string }
  | { action: "openPage"; page: PageRef }
  | { action: "search"; query: string }
  | { action: "capture" }
  | { action: "record" };
export type ShortcutRequest = ShortcutAction & { id: number };
export type ShortcutHandler = (request: ShortcutAction) => Promise<object>;

function errorCode(problem: unknown) {
  const message = problem instanceof Error ? problem.message : "";

  return KNOWN_ERRORS.includes(message) ? message : FAILED;
}

async function answer(request: ShortcutRequest, handle: ShortcutHandler) {
  const reply = await handle(request).then(
    (value) => ({ ok: true, value }),
    (problem) => ({ ok: false, error: errorCode(problem) }),
  );

  await command("app_shortcut_reply", { id: request.id, reply });
}

async function answerWaiting(handle: ShortcutHandler) {
  const waiting = await command<ShortcutRequest[]>("app_shortcut_requests");

  await Promise.all(waiting.map((request) => answer(request, handle)));
}

export function useAppShortcuts(handle: ShortcutHandler | null) {
  const latest = useRef(handle);
  const listening = !!handle;

  latest.current = handle;
  useEffect(() => {
    if (!listening || !isTauri()) return;
    let live = true;
    const run: ShortcutHandler = (request) =>
      latest.current?.(request) ?? Promise.reject(Error(NOT_READY));
    const check = () => {
      if (live) void answerWaiting(run).catch(() => {});
    };
    const attached = listen(REQUESTED, check);

    void attached.then(check);

    return () => {
      live = false;
      void attached.then((stop) => stop());
    };
  }, [listening]);
}

const refuse: ShortcutHandler = () => Promise.reject(Error(NOT_READY));

export function useAppShortcutsBeforeSetup(ready: boolean) {
  useAppShortcuts(ready ? refuse : null);
}
