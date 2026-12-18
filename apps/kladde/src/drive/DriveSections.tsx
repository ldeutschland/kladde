import type { ReactNode } from "react";
import { Clock, HardDrive, Pin, Trash2, type LucideIcon } from "lucide-react";
import type { T, Word } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import type { Guard } from "./guard";
import { TransfersButton } from "./TransfersPanel";
import { IndexingPill } from "./DriveIndexing";
import {
  DRIVE_OFFLINE,
  DRIVE_RECENT,
  DRIVE_ROOT,
  DRIVE_TRASH,
} from "./driveSteps";

const SECTIONS: [string, Word, Word, LucideIcon][] = [
  [DRIVE_ROOT, "driveAllFiles", "driveAllFiles", HardDrive],
  [DRIVE_RECENT, "driveRecent", "driveRecent", Clock],
  [DRIVE_OFFLINE, "driveOffline", "driveOfflineTitle", Pin],
  [DRIVE_TRASH, "driveTrashTitle", "driveTrashTitle", Trash2],
];

export function DriveSections({
  current,
  open,
  t,
}: {
  current: string;
  open: (step: string) => void;
  t: T;
}) {
  return (
    <nav className="drivesections" aria-label={t("driveSections")}>
      {SECTIONS.map(([target, word, short, Icon]) => (
        <button
          key={target}
          aria-label={word === short ? undefined : t(word)}
          title={t(word)}
          aria-current={current === target ? "true" : undefined}
          onClick={() => open(target)}
        >
          <Icon aria-hidden="true" />
          {t(short)}
        </button>
      ))}
    </nav>
  );
}

interface SectionBarProps {
  drive: Notebook;
  current: string;
  title: string;
  open: (step: string) => void;
  sections: boolean;
  guard: Guard;
  t: T;
  lang: string;
  children?: ReactNode;
}

export function SectionBar(props: SectionBarProps) {
  const { drive, open, guard, t, lang } = props;

  return (
    <div className="drivebar">
      <div className="drivebarline">
        <nav className="drivecrumbs" aria-label={t("breadcrumb")}>
          <button onClick={() => open(DRIVE_ROOT)}>
            <HardDrive />
            {t("drive")}
          </button>
          <span className="slash">/</span>
          <button aria-current="page">{props.title}</button>
        </nav>
        {props.children}
        {props.sections && (
          <div className="drivestatus">
            <IndexingPill space={drive.id} className="driveindexing" t={t} />
            <TransfersButton drive={drive} guard={guard} t={t} lang={lang} />
          </div>
        )}
      </div>
      {props.sections && (
        <div className="drivebarline drivetoolline">
          <DriveSections current={props.current} open={open} t={t} />
        </div>
      )}
    </div>
  );
}
