import { Check } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { Panel } from "../ui/dialog";
import type { MenuEntry as ContextEntry } from "../ui/ContextMenu";
import { DRIVE_OFFLINE, DRIVE_RECENT, DRIVE_ROOT } from "./driveSteps";
import type { Guard } from "./guard";
import { TransfersCapsule } from "./TransfersPanel";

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
  guard: Guard;
  t: T;
  lang: string;
}

function DriveSegments({
  step,
  open,
  t,
}: Omit<HeadProps, "drive" | "title" | "guard" | "lang">) {
  return (
    <div
      className="segmented drivesegments"
      role="radiogroup"
      aria-label={t("drive")}
    >
      {SEGMENTS.map(([target, word]) => (
        <button
          key={target}
          role="radio"
          aria-checked={step === target}
          onClick={() => step !== target && open(target)}
        >
          {t(word)}
        </button>
      ))}
    </div>
  );
}

export function PhoneDriveHead(props: HeadProps) {
  const { drive, title, step, guard, t, lang } = props;
  const segmented = SEGMENTS.some(([target]) => target === step);

  return (
    <header className="drivephonehead">
      <h1>{title}</h1>
      <TransfersCapsule drive={drive} guard={guard} t={t} lang={lang} />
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

export function DriveToolBar({ entries }: { entries: SheetEntry[] }) {
  return (
    <div className="drivephonetools" role="toolbar">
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
      <div className="driveactionlist" role="menu" aria-label={title}>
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
            {entry.checked && <Check />}
          </button>
        ))}
      </div>
    </Panel>
  );
}
