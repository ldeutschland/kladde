import { useEffect } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { command } from "../platform/native";
import {
  INVALID,
  NOT_READY,
  applyFinderChange,
  checkedRequest,
  finderError,
  type FinderRequest,
} from "./finderRequests";
import { existingDrive } from "./useDrive";

const REQUESTED = "drive-finder";

async function answer(request: FinderRequest) {
  const reply = await existingDrive()
    .then((drive) => {
      if (!drive) throw Error(NOT_READY);

      return applyFinderChange(drive, request);
    })
    .then(
      (item) => ({ ok: true, item }),
      (problem) => ({ ok: false, error: finderError(problem) }),
    );

  await command("drive_finder_reply", { request: request.request, reply });
}

async function answerWaiting() {
  const waiting = await command<unknown>("drive_finder_requests");
  const requests = Array.isArray(waiting) ? waiting : [];

  for (const raw of requests) {
    const request = checkedRequest(raw);

    if (request) await answer(request);
    else await refuse(raw);
  }
}

async function refuse(raw: unknown) {
  const request = (raw as { request?: unknown } | null)?.request;

  if (!Number.isSafeInteger(request)) return;
  await command("drive_finder_reply", {
    request,
    reply: { ok: false, error: INVALID },
  });
}

export function useFinderRequests() {
  useEffect(() => {
    if (!isTauri()) return;
    let live = true;
    let chain = Promise.resolve();
    const check = () => {
      if (!live) return;
      chain = chain.then(() => answerWaiting().catch(() => undefined));
    };
    const attached = listen(REQUESTED, check);

    void attached.then(check);

    return () => {
      live = false;
      void attached.then((stop) => stop());
    };
  }, []);
}
