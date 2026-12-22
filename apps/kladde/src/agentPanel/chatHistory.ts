import type { AgentRun } from "../ai/AgentRun";
import { SHARED_PAGES } from "./chatStore";
import type { Item } from "./types";

function changedPages(item: Item) {
  return item.undone ? [] : (item.changes ?? []).map((change) => change.id);
}

function pagesBehind(item: Item) {
  return [
    ...(item.shared ?? []),
    ...(item.carried ?? []),
    ...changedPages(item),
  ];
}

function knownPages(history: Item[], index: number) {
  return history[index].carried
    ? pagesBehind(history[index])
    : history.slice(0, index + 1).flatMap(pagesBehind);
}

function listIsFull(item: Item) {
  return [item.shared, item.carried].some(
    (pages) => (pages?.length ?? 0) >= SHARED_PAGES,
  );
}

function excludesAnything({ book, drive }: AgentRun) {
  return [book, drive].some(
    (place) =>
      !!place && [...place.pages.values()].some((page) => page.aiExcluded),
  );
}

export function sendableHistory(
  history: Item[],
  task: AgentRun,
  onDevice: boolean,
) {
  const excluded = task.exclusions();
  const excludes = excludesAnything(task);
  const withheld = history.map(
    (item, index) =>
      item.role === "assistant" &&
      ((!!item.local && !onDevice) ||
        (excludes && listIsFull(item)) ||
        knownPages(history, index).some(excluded)),
  );

  return history.filter(
    (item, index) => !withheld[item.role === "user" ? index + 1 : index],
  );
}

export function carriedPages(history: Item[]) {
  return [...new Set(history.flatMap(pagesBehind))].slice(0, SHARED_PAGES);
}

export function sharedPages(task: AgentRun) {
  const openDraft = (id: string) =>
    task.changes.has(id) && !task.book.pages.has(id);

  return [...task.shared].filter((id) => !openDraft(id)).slice(0, SHARED_PAGES);
}
