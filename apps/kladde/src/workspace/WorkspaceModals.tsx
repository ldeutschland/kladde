import { emptyTrash, erasePage, restorePage } from "./commands";
import { ModalLayer, type ModalActions, type ModalState } from "./ModalLayer";
import { newWorkspace, switchBook } from "./pageActions";
import type { WorkspaceScope } from "./useWorkspaceViews";
import type { Modal } from "./types";

export function WorkspaceModals({ workspace }: { workspace: WorkspaceScope }) {
  return (
    <ModalLayer
      state={modalStateFor(workspace)}
      actions={modalActionsFor(workspace)}
    />
  );
}

function modalStateFor(workspace: WorkspaceScope): ModalState {
  return {
    modal: workspace.overlays.modal,
    book: workspace.book,
    books: workspace.books,
    entry: workspace.navigation.entry,
    database: workspace.database,
    all: workspace.all,
    search: workspace.search,
    sync: workspace.sync,
    shared: workspace.shared,
    photo: workspace.overlays.photo,
    t: workspace.t,
    lang: workspace.lang,
    theme: workspace.theme,
    mobile: workspace.mobile,
    dark: workspace.dark,
    ask: workspace.ask,
    back: backFor(workspace),
  };
}

function backFor(workspace: WorkspaceScope) {
  const { parent, setModal } = workspace.overlays;

  if (parent !== "settings") return undefined;

  return { label: workspace.t("settings"), go: () => setModal("settings") };
}

function modalActionsFor(workspace: WorkspaceScope): ModalActions {
  const { book, t, ask, overlays, navigation, toasts, changeBook } = workspace;

  return {
    close: () => overlays.setModal(null),
    closeCapture: overlays.closeCapture,
    captured: (space, key, notice) => {
      overlays.closeCapture();
      if (space !== book.id) return void changeBook(space, notice);
      void navigation.open(key);
      if (notice) toasts.notify(notice);
    },
    insertNote: workspace.editor.insertNote,
    notify: toasts.notify,
    open: navigation.open,
    changeBook,
    reloadBooks: workspace.reloadBooks,
    restore: (target) => void restorePage(book, target),
    erase: (target) => void erasePage(book, ask, t, target),
    emptyTrash: () => void emptyTrash(book, ask, t),
    palette: paletteActionsFor(workspace),
    settings: settingsActionsFor(workspace),
    books: booksActionsFor(workspace),
  };
}

function booksActionsFor(workspace: WorkspaceScope): ModalActions["books"] {
  const { context, overlays } = workspace;

  return {
    close: () => overlays.setModal(null),
    open: (target) => void switchBook(context, target),
    create: () => void newWorkspace(context),
    changeBook: workspace.changeBook,
    reloadBooks: workspace.reloadBooks,
    notify: workspace.toasts.notify,
  };
}

function paletteActionsFor(workspace: WorkspaceScope): ModalActions["palette"] {
  const { setModal } = workspace.overlays;
  const leave = (action: () => void) => {
    workspace.search.setReturnTo(null);
    action();
  };

  return {
    openFound: workspace.openFound,
    openInDrive: (item) => leave(() => workspace.openInDrive(item)),
    askAi: (text) => leave(() => workspace.openAi("chat", text)),
    createPage: () => leave(workspace.quick.page),
    createDatabase: () => leave(workspace.quick.database),
    settings: () => leave(() => setModal("settings")),
    shortcuts: () => leave(() => setModal("shortcuts")),
    close: () => leave(() => setModal(null)),
  };
}

function settingsActionsFor(
  workspace: WorkspaceScope,
): ModalActions["settings"] {
  const { setModal, showFrom } = workspace.overlays;
  const notify = workspace.toasts.notify;
  const show = (modal: Modal) => () => showFrom("settings", modal);

  return {
    close: () => setModal(null),
    sync: show("sync"),
    ai: workspace.setupAi,
    semantic: show("semantic"),
    drive: show("drive"),
    transfer: show("transfer"),
    snapshots: show("snapshots"),
    clipper: show("clipper"),
    privacy: show("privacy"),
    licenses: show("licenses"),
    support: show("support"),
    shortcuts: show("shortcuts"),
    books: show("books"),
    newBook: () => void newWorkspace(workspace.context),
    open: workspace.navigation.open,
    notify,
  };
}
