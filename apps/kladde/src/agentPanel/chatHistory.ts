import type { AgentRun } from "../ai/AgentRun";
import { SHARED_PAGES } from "./chatStore";
import type { Item } from "./types";

function pagesBehind(item: Item) {
  return [...(item.shared ?? []), ...(item.carried ?? [])];
}

export function sendableHistory(
  history: Item[],
  task: AgentRun,
  onDevice: boolean,
) {
  const excluded = task.exclusions();
  const withheld = (reply: Item | undefined) =>
    !!reply &&
    ((!!reply.local && !onDevice) || pagesBehind(reply).some(excluded));

  return history.filter(
    (item, index) =>
      !withheld(item.role === "user" ? history[index + 1] : item),
  );
}

export function carriedPages(history: Item[]) {
  return [...new Set(history.flatMap(pagesBehind))].slice(0, SHARED_PAGES);
}

export function sharedPages(task: AgentRun) {
  const ownDraft = (id: string) => task.changes.get(id)?.original === null;

  return [...task.shared].filter((id) => !ownDraft(id)).slice(0, SHARED_PAGES);
}
