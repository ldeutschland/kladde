import { useState, type RefObject } from "react";
import { HardDrive, RotateCcw, Trash2, X } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook, Page } from "../notebook/notebook";
import { useAsk } from "../ui/dialog";
import {
  emptyTrash,
  erasePage,
  restorePage,
  trashedRoots,
} from "../workspace/commands";
import { recorded } from "./useDriveUndo";
import { useViewMenus } from "./useViewMenus";
import type { MenuEntry } from "../workspace/nativeMenus";
import { driveItem, type DriveItem } from "./drive";
import { iconOf } from "./driveIcons";
import { formatBytes, formatDate } from "./driveFormat";
import { DRIVE_ROOT } from "./driveSteps";
import { useGuard, type Guard } from "./guard";
import { useFocusOnArrival } from "./useFocusOnArrival";

interface TrashProps {
  drive: Notebook;
  step: string;
  open: (step: string) => void;
  mobile?: boolean;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}

interface Trashed {
  item: DriveItem;
  page: Page;
}

function trashed(drive: Notebook): Trashed[] {
  return trashedRoots(drive)
    .flatMap((page) => {
      const item = driveItem(page);

      return item ? [{ item, page }] : [];
    })
    .sort((a, b) => (b.page.archived ?? 0) - (a.page.archived ?? 0));
}

function TrashRow({
  entry,
  drive,
  ask,
  guard,
  t,
  lang,
}: {
  entry: Trashed;
  drive: Notebook;
  ask: ReturnType<typeof useAsk>[0];
  guard: Guard;
  t: T;
  lang: string;
}) {
  const { item, page } = entry;
  const Icon = iconOf(item);

  return (
    <div className="driverow drivetrashrow" role="listitem">
      <span className="drivename">
        <Icon />
        <span>{item.name}</span>
      </span>
      <span className="drivemeta">{formatDate(page.archived ?? 0, lang)}</span>
      <span className="drivemeta">
        {item.kind === "file" ? formatBytes(item.size, lang) : "—"}
      </span>
      <span className="driverowactions">
        <button
          aria-label={t("restore") + ": " + item.name}
          title={t("restore")}
          onClick={() =>
            guard(() =>
              recorded(drive, [item.id], () => restorePage(drive, item.id)),
            )
          }
        >
          <RotateCcw />
        </button>
        <button
          className="danger"
          aria-label={t("erase") + ": " + item.name}
          title={t("erase")}
          onClick={() => guard(() => erasePage(drive, ask, t, page))}
        >
          <X />
        </button>
      </span>
    </div>
  );
}

function TrashBar({
  open,
  t,
  empty,
}: {
  open: (step: string) => void;
  t: T;
  empty: (() => void) | null;
}) {
  return (
    <div className="drivebar">
      <nav className="drivecrumbs" aria-label={t("breadcrumb")}>
        <button onClick={() => open(DRIVE_ROOT)}>
          <HardDrive />
          {t("drive")}
        </button>
        <span className="slash">/</span>
        <button aria-current="page">{t("driveTrashTitle")}</button>
      </nav>
      {empty && (
        <button className="danger" onClick={empty}>
          <Trash2 />
          {t("emptyTrash")}
        </button>
      )}
    </div>
  );
}

function emptyEntries(t: T, empty: (() => void) | null): MenuEntry[] {
  if (!empty) return [];

  return [
    {
      id: "emptyTrash",
      title: t("emptyTrash"),
      symbol: "trash",
      group: 0,
      destructive: true,
      run: empty,
    },
  ];
}

export function DriveTrash({
  drive,
  step,
  open,
  mobile,
  t,
  lang,
  viewRef,
}: TrashProps) {
  const [ask, asking] = useAsk(t);
  const [problem, setProblem] = useState("");
  const guard = useGuard(setProblem);

  useFocusOnArrival(step, viewRef);
  const entries = trashed(drive);
  const empty = () => guard(() => emptyTrash(drive, ask, t));
  const menus = useViewMenus({
    drive,
    mobile: !!mobile,
    title: t("driveTrashTitle"),
    more: emptyEntries(t, entries.length ? empty : null),
    t,
    guard,
  });

  return (
    <article className="driveview" ref={viewRef} data-view={step} tabIndex={-1}>
      <TrashBar open={open} t={t} empty={entries.length ? empty : null} />
      {problem && (
        <p className="driveproblem" role="alert">
          {problem}
        </p>
      )}
      {entries.length ? (
        <div
          className="drivelist"
          role="list"
          aria-label={t("driveTrashTitle")}
        >
          <div className="drivehead drivetrashrow" aria-hidden="true">
            <span>{t("name")}</span>
            <span>{t("driveDeletedAt")}</span>
            <span>{t("driveSize")}</span>
            <span />
          </div>
          {entries.map((entry) => (
            <TrashRow
              key={entry.item.id}
              entry={entry}
              drive={drive}
              ask={ask}
              guard={guard}
              t={t}
              lang={lang}
            />
          ))}
        </div>
      ) : (
        <div className="driveempty">
          <Trash2 />
          <p>{t("driveTrashEmpty")}</p>
        </div>
      )}
      {asking}
      {menus.nodes}
    </article>
  );
}
