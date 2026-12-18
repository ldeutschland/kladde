import { Suspense } from "react";
import {
  ArrowLeftRight,
  BookCopy,
  ChevronRight,
  Cloud,
  DatabaseBackup,
  HardDrive,
  Keyboard,
  LifeBuoy,
  Monitor,
  Moon,
  Plus,
  Scale,
  Scissors,
  ShieldCheck,
  Sparkles,
  Sun,
} from "lucide-react";
import type { Entry, Notebook } from "../notebook/notebook";
import { LANGUAGE_CHOICES, type T } from "../locale/locale";
import type { Ask } from "../ui/dialog";
import { Panel } from "../ui/dialog";
import { Select } from "../ui/Select";
import { syncLabel, type SyncStatus } from "../sync/sync";
import { SemanticEntry } from "../search/SemanticSettings";
import { DestinationSettings, Templates } from "./lazyParts";

const THEMES = [
  ["system", Monitor],
  ["light", Sun],
  ["dark", Moon],
] as const;
const BROWSER_EXTENSION = import.meta.env.VITE_KLADDE_BROWSER_EXTENSION === "1";

export interface SettingsActions {
  close: () => void;
  sync: () => void;
  ai: () => void;
  semantic: () => void;
  drive: () => void;
  transfer: () => void;
  snapshots: () => void;
  clipper: () => void;
  privacy: () => void;
  licenses: () => void;
  support: () => void;
  shortcuts: () => void;
  books: () => void;
  newBook: () => void;
  open: (target: string | null) => Promise<void>;
  notify: (text: string) => void;
}

function GeneralSettings({
  book,
  t,
  lang,
  theme,
}: {
  book: Notebook;
  t: T;
  lang: string;
  theme: string;
}) {
  return (
    <>
      <h3>{t("general")}</h3>
      <section className="settinggroup">
        <label>
          {t("language")}
          <Select
            label={t("language")}
            value={lang}
            choices={LANGUAGE_CHOICES}
            change={(next) => book.settings.set("language", next)}
          />
        </label>
        <div className="settingrow">
          <span>{t("theme")}</span>
          <div className="segmented" role="radiogroup" aria-label={t("theme")}>
            {THEMES.map(([key, Icon]) => (
              <button
                key={key}
                role="radio"
                aria-checked={theme === key}
                onClick={() => book.settings.set("theme", key)}
              >
                <Icon />
                {t(key)}
              </button>
            ))}
          </div>
        </div>
      </section>
    </>
  );
}

function WorkspaceSettings({
  book,
  entry,
  t,
  ask,
  sync,
  actions,
}: {
  book: Notebook;
  entry: Entry | null;
  t: T;
  ask: Ask;
  sync: SyncStatus;
  actions: SettingsActions;
}) {
  return (
    <>
      <h3>{t("workspace")}</h3>
      <section className="settinggroup">
        <button onClick={actions.sync}>
          <Cloud />
          {t("sync")}
          <span className={"syncbadge " + sync.phase}>
            {syncLabel(sync, t)}
          </span>
          <ChevronRight className="trail" />
        </button>
        <button onClick={actions.ai}>
          <Sparkles />
          {t("ai")}
          <ChevronRight className="trail" />
        </button>
        <SemanticEntry book={book} t={t} open={actions.semantic} />
        <button onClick={actions.drive}>
          <HardDrive />
          {t("drive")}
          <ChevronRight className="trail" />
        </button>
        <button onClick={actions.transfer}>
          <ArrowLeftRight />
          {t("transfer")}
          <ChevronRight className="trail" />
        </button>
        <button onClick={actions.snapshots}>
          <DatabaseBackup />
          {t("snapshots")}
          <ChevronRight className="trail" />
        </button>
        <Suspense fallback={null}>
          <Templates
            book={book}
            current={entry}
            ask={ask}
            t={t}
            open={actions.open}
            notify={actions.notify}
          />
        </Suspense>
        <button onClick={actions.books}>
          <BookCopy />
          {t("manageBooks")}
          <ChevronRight className="trail" />
        </button>
        <button onClick={actions.newBook}>
          <Plus />
          {t("newBook")}
        </button>
      </section>
    </>
  );
}

function AppSettings({
  t,
  mobile,
  actions,
}: {
  t: T;
  mobile: boolean;
  actions: SettingsActions;
}) {
  return (
    <>
      <h3>{t("app")}</h3>
      <section className="settinggroup">
        {!mobile && (
          <button aria-keyshortcuts="Meta+?" onClick={actions.shortcuts}>
            <Keyboard />
            {t("shortcuts")}
            <kbd aria-hidden="true">⌘?</kbd>
            <ChevronRight className="trail" />
          </button>
        )}
        {(mobile || BROWSER_EXTENSION) && (
          <button onClick={actions.clipper}>
            <Scissors />
            {t("webClipper")}
            <ChevronRight className="trail" />
          </button>
        )}
        <button onClick={actions.privacy}>
          <ShieldCheck />
          {t("privacyPolicy")}
          <ChevronRight className="trail" />
        </button>
        <button onClick={actions.licenses}>
          <Scale />
          {t("licenses")}
          <ChevronRight className="trail" />
        </button>
        <button onClick={actions.support}>
          <LifeBuoy />
          {t("support")}
          <ChevronRight className="trail" />
        </button>
      </section>
    </>
  );
}

export function SettingsPanel({
  book,
  entry,
  t,
  lang,
  theme,
  mobile,
  ask,
  sync,
  actions,
}: {
  book: Notebook;
  entry: Entry | null;
  t: T;
  lang: string;
  theme: string;
  mobile: boolean;
  ask: Ask;
  sync: SyncStatus;
  actions: SettingsActions;
}) {
  return (
    <Panel
      title={t("settings")}
      t={t}
      close={actions.close}
      className="settingspanel settingspage"
    >
      <div className="settings">
        <WorkspaceSettings
          book={book}
          entry={entry}
          t={t}
          ask={ask}
          sync={sync}
          actions={actions}
        />
        <Suspense fallback={null}>
          <DestinationSettings book={book} t={t} />
        </Suspense>
        <GeneralSettings book={book} t={t} lang={lang} theme={theme} />
        <AppSettings t={t} mobile={mobile} actions={actions} />
      </div>
    </Panel>
  );
}
