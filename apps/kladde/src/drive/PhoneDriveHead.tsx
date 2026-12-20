import type { KeyboardEvent } from "react";
import { Check, CloudOff, RefreshCw } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { Panel, type Ask } from "../ui/dialog";
import type { MenuEntry as ContextEntry } from "../ui/ContextMenu";
import { DRIVE_OFFLINE, DRIVE_RECENT, DRIVE_ROOT } from "./driveSteps";
import type { Guard } from "./guard";
import { TransfersCapsule } from "./TransfersPanel";
import { DriveSyncNote } from "./DriveSyncBadge";
import { IndexingPill } from "./DriveIndexing";
import { useDriveConnect } from "./useDriveConnect";

const SEGMENTS: [string, "all" | "driveRecent" | "offline"][] = [
  [DRIVE_ROOT, "all"],
  [DRIVE_RECENT, "driveRecent"],
  [DRIVE_OFFLINE, "offline"],
];

interface HeadProps {
  drive: Notebook;
  title: string;
  step: string | null;
  open: (step: string) => void;
  ask: Ask;
  guard: Guard;
  t: T;
  lang: string;
}

const NEXT_KEYS = ["ArrowRight", "ArrowDown"];
const PREVIOUS_KEYS = ["ArrowLeft", "ArrowUp"];

function steppedSegment(step: string | null, key: string) {
  const index = SEGMENTS.findIndex(([target]) => target === step);
  const delta = NEXT_KEYS.includes(key)
    ? 1
    : PREVIOUS_KEYS.includes(key)
      ? -1
      : 0;

  if (!delta || index < 0) return null;

  return SEGMENTS[(index + delta + SEGMENTS.length) % SEGMENTS.length][0];
}

function DriveSegments({
  step,
  open,
  t,
}: Omit<HeadProps, "drive" | "title" | "ask" | "guard" | "lang">) {
  return (
    <div
      className="segmented drivesegments"
      role="radiogroup"
      aria-label={t("drive")}
      onKeyDown={(e) => {
        const next = steppedSegment(step, e.key);

        if (!next) return;
        e.preventDefault();
        open(next);
      }}
    >
      {SEGMENTS.map(([target, word]) => (
        <button
          key={target}
          role="radio"
          aria-checked={step === target}
          tabIndex={step === target ? 0 : -1}
          onClick={() => step !== target && open(target)}
        >
          {t(word)}
        </button>
      ))}
    </div>
  );
}

function PhoneSyncState({ drive, ask, guard, t, lang }: HeadProps) {
  const sync = useDriveConnect(drive, ask, t, lang);

  if (sync.state !== "local")
    return <DriveSyncNote drive={drive.id} t={t} guard={guard} />;

  return (
    <button
      className="drivesyncnote"
      data-local
      disabled={sync.busy}
      onClick={() => guard(sync.offer)}
    >
      {sync.busy ? (
        <RefreshCw className="spin" aria-hidden="true" />
      ) : (
        <CloudOff aria-hidden="true" />
      )}
      {sync.busy ? t("syncing") : t("driveOnlyHere") + " · " + t("sync")}
    </button>
  );
}

export function PhoneDriveHead(props: HeadProps) {
  const { drive, title, step, guard, t, lang } = props;
  const segmented = SEGMENTS.some(([target]) => target === step);

  return (
    <header className="drivephonehead">
      <h1>{title}</h1>
      <div className="drivephonestatus">
        <PhoneSyncState {...props} />
        <TransfersCapsule drive={drive} guard={guard} t={t} lang={lang} />
        <IndexingPill
          space={drive.id}
          className="drivecapsule driveindexing"
          t={t}
        />
      </div>
      {segmented && <DriveSegments {...props} />}
    </header>
  );
}

export interface SheetEntry {
  id: string;
  title: string;
  run: () => void;
  destructive?: boolean;
  disabled?: boolean;
  checked?: boolean;
}

export function sheetEntries(entries: ContextEntry[]): SheetEntry[] {
  return entries.flatMap((entry, index) =>
    entry === "separator"
      ? []
      : [
          {
            id: "entry" + index,
            title: entry.label,
            run: entry.run,
            destructive: entry.danger,
            disabled: entry.disabled,
          },
        ],
  );
}

export function DriveToolBar({
  entries,
  label,
}: {
  entries: SheetEntry[];
  label: string;
}) {
  return (
    <div className="drivephonetools" role="toolbar" aria-label={label}>
      {entries.map((entry) => (
        <button
          key={entry.id}
          data-danger={entry.destructive || undefined}
          disabled={entry.disabled}
          onClick={entry.run}
        >
          {entry.title}
        </button>
      ))}
    </div>
  );
}

function sheetKeys(e: KeyboardEvent<HTMLElement>) {
  const delta = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;

  if (!delta) return;
  const items = Array.from(
    e.currentTarget.querySelectorAll<HTMLButtonElement>("button:enabled"),
  );
  const at = items.indexOf(document.activeElement as HTMLButtonElement);

  e.preventDefault();
  items[(at + delta + items.length) % items.length]?.focus();
}

export function DriveActionSheet({
  title,
  entries,
  close,
  t,
}: {
  title: string;
  entries: SheetEntry[];
  close: () => void;
  t: T;
}) {
  return (
    <Panel title={title} close={close} t={t} className="driveactions">
      <div
        className="driveactionlist"
        role="menu"
        aria-label={title}
        onKeyDown={sheetKeys}
      >
        {entries.map((entry) => (
          <button
            key={entry.id}
            role="menuitem"
            data-danger={entry.destructive || undefined}
            disabled={entry.disabled}
            onClick={() => {
              close();
              entry.run();
            }}
          >
            <span>{entry.title}</span>
            {entry.checked && (
              <>
                <Check aria-hidden="true" />
                <span className="hidden">{t("driveChosen")}</span>
              </>
            )}
          </button>
        ))}
      </div>
    </Panel>
  );
}
