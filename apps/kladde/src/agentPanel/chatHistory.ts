import type { AgentRun } from "../ai/AgentRun";
import { SHARED_PAGES } from "./chatStore";
import type { Item } from "./types";

function pagesBehind(item: Item) {
  return [
    ...(item.shared ?? []),
    ...(item.carried ?? []),
    ...(item.changes ?? []).map((change) => change.id),
  ];
}

function answersBehind(history: Item[], index: number) {
  return history.slice(history[index].carried ? index : 0, index + 1);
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

function discardedPages(history: Item[], { book }: AgentRun) {
  const discarded = history
    .filter((item) => item.undone)
    .flatMap((item) => item.changes ?? [])
    .filter((change) => change.discarded && !book.pages.has(change.id));

  return new Set(discarded.map((change) => change.id));
}

export function sendableHistory(
  history: Item[],
  task: AgentRun,
  onDevice: boolean,
) {
  const excluded = task.exclusions();
  const excludes = excludesAnything(task);
  const discarded = discardedPages(history, task);
  const usesExcluded = (item: Item) =>
    (excludes && listIsFull(item)) ||
    pagesBehind(item).some((id) => !discarded.has(id) && excluded(id));
  const withheld = history.map(
    (item, index) =>
      item.role === "assistant" &&
      ((!!item.local && !onDevice) ||
        answersBehind(history, index).some(usesExcluded)),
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
