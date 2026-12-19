import { useEffect } from "react";
import { openRow } from "../workspace/pageActions";
import type { Modal } from "../workspace/types";
import type { WorkspaceModel } from "../workspace/useWorkspaceModel";
import {
  NOT_FOUND,
  appendToPage,
  bookFor,
  saveQuickNote,
  savePage,
  shownEntry,
  type PageRef,
} from "./shortcutPages";
import { useAppShortcuts, type ShortcutAction } from "./useAppShortcuts";

const CAPTURING: Modal[] = ["capture", "voice", "record"];
let arriving: PageRef | null = null;

async function showPage(model: WorkspaceModel, id: string) {
  const entry = await shownEntry(model.book, id);

  model.overlays.setModal(null);
  model.overlays.setPopup(null);
  if (entry.kind === "row") return openRow(model.context, id);
  await model.navigation.open(id);
}

export async function openPage(model: WorkspaceModel, page: PageRef) {
  if (page.space === model.book.id) return showPage(model, page.id);
  if (!model.books.some(([id]) => id === page.space)) throw Error(NOT_FOUND);
  await model.book.flush();
  arriving = page;

  try {
    await model.changeBook(page.space);
  } catch (problem) {
    arriving = null;
    throw problem;
  }
}

function showSearch(model: WorkspaceModel, query: string) {
  model.search.restart();
  model.search.setQuery(query);
  model.overlays.setModal("search");
}

function showCapture(model: WorkspaceModel, modal: "capture" | "voice") {
  if (!CAPTURING.includes(model.overlays.modal)) model.overlays.setModal(modal);
}

async function saved(model: WorkspaceModel, request: ShortcutAction) {
  switch (request.action) {
    case "quickNote":
      return saveQuickNote(
        await bookFor(model.book, request.space),
        request.text,
      );
    case "createPage":
      return savePage(
        await bookFor(model.book, request.space),
        request.title,
        request.text,
      );
    case "append":
      return appendToPage(
        await bookFor(model.book, request.page.space),
        request.page.id,
        request.text,
      );
    default:
      return null;
  }
}

async function shown(model: WorkspaceModel, request: ShortcutAction) {
  if (request.action === "openPage") await openPage(model, request.page);
  if (request.action === "search") showSearch(model, request.query);
  if (request.action === "capture") showCapture(model, "capture");
  if (request.action === "record") showCapture(model, "voice");

  return {};
}

async function run(model: WorkspaceModel, request: ShortcutAction) {
  const page = await saved(model, request);

  return page ? { page } : shown(model, request);
}

export function useWorkspaceShortcuts(model: WorkspaceModel) {
  useAppShortcuts((request) => run(model, request));
  useEffect(() => {
    const page = arriving;

    if (page?.space !== model.book.id) return;
    arriving = null;
    void showPage(model, page.id).catch(() => {});
  }, [model.book]);
}
