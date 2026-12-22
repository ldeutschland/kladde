import { useState, type RefObject } from "react";
import { RotateCcw, Trash2, X } from "lucide-react";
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
import { DRIVE_TRASH } from "./driveSteps";
import { SectionBar } from "./DriveSections";
import { useStickyBar } from "./useStickyBar";
import { useGuard, type Guard } from "./guard";
import { ImportProblem } from "./Problem";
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
      <span className="drivemeta" data-column="deleted">
        {formatDate(page.archived ?? 0, lang)}
      </span>
      <span className="drivemeta" data-column="size">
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
  useStickyBar(viewRef);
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
      <SectionBar
        drive={drive}
        current={DRIVE_TRASH}
        title={t("driveTrashTitle")}
        open={open}
        sections={!mobile}
        guard={guard}
        t={t}
        lang={lang}
      >
        {entries.length > 0 && (
          <button className="danger driveemptytrash" onClick={empty}>
            <Trash2 />
            {t("emptyTrash")}
          </button>
        )}
      </SectionBar>
      {problem && (
        <p className="driveproblem" role="alert">
          {problem}
        </p>
      )}
      <ImportProblem t={t} />
      {entries.length ? (
        <div
          className="drivelist"
          role="list"
          aria-label={t("driveTrashTitle")}
        >
          <div className="drivehead drivetrashrow" aria-hidden="true">
            <span>{t("name")}</span>
            <span data-column="deleted">{t("driveDeletedAt")}</span>
            <span data-column="size">{t("driveSize")}</span>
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
