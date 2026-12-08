import { useState, type RefObject } from "react";
import { Clock, FolderOpen, HardDrive } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { driveItem, drivePlace, type DriveItem } from "./drive";
import { useFileOpening } from "./driveActions";
import { formatDate } from "./driveFormat";
import { iconOf } from "./driveIcons";
import { DrivePreview } from "./DrivePreview";
import { DRIVE_ROOT, driveStep } from "./driveSteps";
import { useGuard } from "./guard";
import { PhoneDriveHead } from "./PhoneDriveHead";
import { useViewMenus } from "./useViewMenus";
import { useFocusOnArrival } from "./useFocusOnArrival";

const RECENT_LIMIT = 100;

interface RecentProps {
  drive: Notebook;
  step: string;
  mobile?: boolean;
  open: (step: string) => void;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}

interface Recent {
  item: DriveItem;
  changed: number;
}

export function recentFiles(drive: Notebook): Recent[] {
  return [...drive.pages.values()]
    .filter((page) => page.kind === "file" && !page.archived)
    .sort((a, b) => b.updated - a.updated)
    .slice(0, RECENT_LIMIT)
    .flatMap((page) => {
      const item = driveItem(page);

      return item ? [{ item, changed: page.updated }] : [];
    });
}

function RecentRow({
  entry,
  props,
  openFile,
}: {
  entry: Recent;
  props: RecentProps;
  openFile: (item: DriveItem) => void;
}) {
  const { drive, t, lang, open } = props;
  const { item } = entry;
  const Icon = iconOf(item);

  return (
    <div className="driverow driverecentrow" role="listitem">
      <button className="drivename" onClick={() => openFile(item)}>
        <Icon />
        <span>{item.name}</span>
      </button>
      <span className="drivemeta">
        {drivePlace(drive, item.parent, t("drive"))}
      </span>
      <span className="drivemeta">{formatDate(entry.changed, lang)}</span>
      <span className="driverowactions">
        <button
          aria-label={t("driveShowInFolder") + ": " + item.name}
          title={t("driveShowInFolder")}
          onClick={() => open(driveStep(item.parent))}
        >
          <FolderOpen />
        </button>
      </span>
    </div>
  );
}

function RecentBar({ props }: { props: RecentProps }) {
  const { t, open } = props;

  return (
    <div className="drivebar">
      <nav className="drivecrumbs" aria-label={t("breadcrumb")}>
        <button onClick={() => open(DRIVE_ROOT)}>
          <HardDrive />
          {t("drive")}
        </button>
        <span className="slash">/</span>
        <button aria-current="page">{t("driveRecent")}</button>
      </nav>
    </div>
  );
}

export function DriveRecent(props: RecentProps) {
  const { drive, step, t, viewRef } = props;
  const [problem, setProblem] = useState("");
  const guard = useGuard(setProblem);

  useFocusOnArrival(step, viewRef);
  const files = useFileOpening(drive, guard);
  const entries = recentFiles(drive);
  const menus = useViewMenus({
    drive,
    mobile: !!props.mobile,
    title: t("driveRecent"),
    more: [],
    t,
    guard,
  });

  return (
    <article className="driveview" ref={viewRef} data-view={step} tabIndex={-1}>
      {props.mobile ? (
        <PhoneDriveHead
          drive={drive}
          title={t("driveRecent")}
          step={step}
          open={props.open}
          guard={guard}
          t={t}
          lang={props.lang}
        />
      ) : (
        <RecentBar props={props} />
      )}
      {problem && (
        <p className="driveproblem" role="alert">
          {problem}
        </p>
      )}
      {menus.busy && (
        <p className="drivenote" role="status">
          {menus.busy}
        </p>
      )}
      {entries.length ? (
        <div className="drivelist" role="list" aria-label={t("driveRecent")}>
          <div className="drivehead driverecentrow" aria-hidden="true">
            <span>{t("name")}</span>
            <span>{t("driveLocation")}</span>
            <span>{t("driveModified")}</span>
            <span />
          </div>
          {entries.map((entry) => (
            <RecentRow
              key={entry.item.id}
              entry={entry}
              props={props}
              openFile={files.openFile}
            />
          ))}
        </div>
      ) : (
        <div className="driveempty">
          <Clock />
          <p>{t("driveRecentEmpty")}</p>
        </div>
      )}
      {files.shown && (
        <DrivePreview
          drive={drive}
          shown={files.shown}
          t={t}
          notify={setProblem}
          show={files.setShown}
          close={() => files.setShown(null)}
        />
      )}
      {menus.nodes}
    </article>
  );
}
