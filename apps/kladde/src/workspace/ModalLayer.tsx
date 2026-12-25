import { Suspense } from "react";
import type { Entry, Notebook, Page } from "../notebook/notebook";
import type { T } from "../locale/locale";
import type { Ask, PanelBack } from "../ui/dialog";
import { Panel } from "../ui/dialog";
import { LoadingLine } from "../ui/LoadingLine";
import type { NoteBlock } from "../capture/Recorder";
import { SyncPanel } from "../sync/SyncPanel";
import { SemanticSettings } from "../search/SemanticSettings";
import { DriveStorageSettings } from "../drive/DriveStorageSettings";
import { Snapshots } from "../files/SnapshotPanel";
import {
  Capture,
  HistoryPanel,
  Licenses,
  PrivacyPolicy,
  Recorder,
  Transfer,
  WebClipper,
} from "./lazyParts";
import { SearchPalette, type PaletteActions } from "./SearchPalette";
import { TrashPanel } from "./Palettes";
import { SettingsPanel, type SettingsActions } from "./SettingsPanel";
import { BooksPanel } from "./BooksPanel";
import type { BooksPanelActions } from "./useBookManager";
import { Support } from "./Support";
import { ShortcutList } from "./ShortcutList";
import type { Search } from "./useSearch";
import type { Sync } from "./useSyncStatus";
import type { Modal } from "./types";

export interface ModalActions {
  close: () => void;
  closeCapture: () => void;
  captured: (space: string, id: string, notice?: string) => void;
  insertNote: (blocks: NoteBlock[]) => void;
  notify: (text: string) => void;
  open: (target: string | null) => Promise<void>;
  changeBook: (id?: string) => Promise<void>;
  reloadBooks: () => Promise<void>;
  restore: (target: string) => void;
  erase: (page: Page) => void;
  emptyTrash: () => void;
  palette: PaletteActions;
  settings: SettingsActions;
  books: BooksPanelActions;
}

export interface ModalState {
  modal: Modal;
  book: Notebook;
  books: [string, string][];
  entry: Entry | null;
  database: Entry | null;
  all: Page[];
  search: Search;
  sync: Sync;
  shared: string[];
  photo: File | undefined;
  t: T;
  lang: string;
  theme: string;
  mobile: boolean;
  dark: boolean;
  ask: Ask;
  back?: PanelBack;
}

function PageModal({
  state,
  actions,
}: {
  state: ModalState;
  actions: ModalActions;
}) {
  const { modal, book, entry, t, lang } = state;

  if (!entry) return null;

  return (
    <Suspense fallback={null}>
      {modal === "record" ? (
        <Recorder
          book={book}
          entry={entry}
          lang={lang}
          t={t}
          insert={actions.insertNote}
          notify={actions.notify}
          close={actions.close}
        />
      ) : (
        <HistoryPanel
          entry={entry}
          database={state.database}
          book={book}
          lang={lang}
          dark={state.dark}
          t={t}
          ask={state.ask}
          notify={actions.notify}
          close={actions.close}
        />
      )}
    </Suspense>
  );
}

function CaptureModal({
  state,
  actions,
}: {
  state: ModalState;
  actions: ModalActions;
}) {
  return (
    <Suspense fallback={null}>
      <Capture
        book={state.book}
        books={state.books}
        shared={state.shared}
        voice={state.modal === "voice"}
        photo={state.photo}
        mobile={state.mobile}
        t={state.t}
        close={actions.closeCapture}
        saved={actions.captured}
      />
    </Suspense>
  );
}

const SETTINGS_PAGE_TITLES = {
  clipper: "webClipper",
  privacy: "privacyPolicy",
  licenses: "licenses",
  support: "support",
  shortcuts: "shortcuts",
  sync: "sync",
  semantic: "semanticSearch",
  drive: "drive",
  transfer: "transfer",
  snapshots: "snapshots",
} as const;

type SettingsPage = keyof typeof SETTINGS_PAGE_TITLES;

interface SettingsPageProps {
  page: SettingsPage;
  state: ModalState;
  actions: ModalActions;
}

function isSettingsPage(modal: Modal): modal is SettingsPage {
  return modal !== null && Object.hasOwn(SETTINGS_PAGE_TITLES, modal);
}

function AppPage({ page, state, actions }: SettingsPageProps) {
  const { t } = state;

  if (page === "privacy") return <PrivacyPolicy lang={state.lang} />;
  if (page === "licenses") return <Licenses t={t} />;
  if (page === "support") return <Support t={t} notify={actions.notify} />;
  if (page === "shortcuts") return <ShortcutList t={t} />;

  return <WebClipper t={t} mobile={state.mobile} />;
}

function DataPage({ page, state, actions }: SettingsPageProps) {
  const { book, t, ask, lang } = state;

  if (page === "semantic")
    return <SemanticSettings book={book} ask={ask} t={t} />;
  if (page === "drive")
    return <DriveStorageSettings ask={ask} t={t} lang={lang} />;
  if (page === "snapshots")
    return (
      <Snapshots t={t} ask={ask} lang={lang} prepare={() => book.flush()} />
    );

  return (
    <Transfer
      book={book}
      t={t}
      ask={ask}
      open={actions.open}
      books={state.books}
      mobile={state.mobile}
    />
  );
}

function SettingsPageContent(props: SettingsPageProps) {
  const { page, state, actions } = props;

  if (page === "sync")
    return (
      <SyncPanel
        book={state.book}
        ask={state.ask}
        t={state.t}
        status={state.sync.seen}
        setStatus={state.sync.setStatus}
        received={state.sync.received}
        changeBook={actions.changeBook}
        reloadBooks={actions.reloadBooks}
      />
    );
  if (
    page === "semantic" ||
    page === "drive" ||
    page === "snapshots" ||
    page === "transfer"
  )
    return <DataPage {...props} />;

  return <AppPage {...props} />;
}

function SettingsPageModal(props: SettingsPageProps) {
  const { page, state, actions } = props;

  return (
    <Panel
      title={state.t(SETTINGS_PAGE_TITLES[page])}
      t={state.t}
      close={actions.close}
      back={state.back}
      className="settingspage"
    >
      <Suspense fallback={<LoadingLine t={state.t} />}>
        <SettingsPageContent {...props} />
      </Suspense>
    </Panel>
  );
}

export function ModalLayer({
  state,
  actions,
}: {
  state: ModalState;
  actions: ModalActions;
}) {
  const { modal, book, t } = state;

  if (modal === "record" || modal === "history")
    return <PageModal key={modal} state={state} actions={actions} />;
  if (modal === "capture" || modal === "voice")
    return <CaptureModal state={state} actions={actions} />;
  if (isSettingsPage(modal))
    return (
      <SettingsPageModal
        key={modal}
        page={modal}
        state={state}
        actions={actions}
      />
    );
  if (modal === "search")
    return (
      <SearchPalette
        book={book}
        all={state.all}
        search={state.search}
        t={t}
        mobile={state.mobile}
        actions={actions.palette}
      />
    );
  if (modal === "books")
    return (
      <BooksPanel
        book={book}
        books={state.books}
        t={t}
        ask={state.ask}
        back={state.back}
        actions={actions.books}
      />
    );
  if (modal === "trash")
    return (
      <TrashPanel
        book={book}
        t={t}
        restore={actions.restore}
        erase={actions.erase}
        emptyTrash={actions.emptyTrash}
        close={actions.close}
      />
    );
  if (modal === "settings")
    return (
      <SettingsPanel
        book={book}
        entry={state.entry}
        t={t}
        lang={state.lang}
        theme={state.theme}
        mobile={state.mobile}
        ask={state.ask}
        sync={state.sync.seen}
        actions={actions.settings}
      />
    );

  return null;
}
