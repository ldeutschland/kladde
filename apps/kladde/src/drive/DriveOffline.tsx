import { useState, type RefObject } from "react";
import { FolderOpen, HardDrive, Pin } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { driveItem, drivePlace, type DriveItem } from "./drive";
import { useFileOpening } from "./driveActions";
import { formatBytes } from "./driveFormat";
import { iconOf } from "./driveIcons";
import { DrivePreview } from "./DrivePreview";
import { DRIVE_ROOT, driveStep } from "./driveSteps";
import { useFileStates, type FileSync } from "./fileStates";
import { useGuard } from "./guard";
import { PhoneDriveHead } from "./PhoneDriveHead";
import { pinOf } from "./pins";
import { PinMark, SyncMark } from "./SyncMark";
import { usePins } from "./usePins";
import { useViewMenus } from "./useViewMenus";
import { useFocusOnArrival } from "./useFocusOnArrival";

interface OfflineProps {
  drive: Notebook;
  step: string;
  mobile?: boolean;
  open: (step: string) => void;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}

const AWAY: (FileSync | undefined)[] = ["cloud", "downloading", undefined];

function driveFiles(drive: Notebook, lang: string) {
  const collator = new Intl.Collator(lang, { numeric: true });

  return [...drive.pages.values()]
    .filter((page) => page.kind === "file" && !page.archived)
    .flatMap((page) => driveItem(page) ?? [])
    .sort((a, b) => collator.compare(a.name, b.name));
}

function OfflineRow({
  item,
  state,
  pinned,
  props,
  openFile,
}: {
  item: DriveItem;
  state?: FileSync;
  pinned: boolean;
  props: OfflineProps;
  openFile: (item: DriveItem) => void;
}) {
  const { drive, t, lang, open } = props;
  const Icon = iconOf(item);

  return (
    <div className="driverow driverecentrow" role="listitem">
      <button className="drivename" onClick={() => openFile(item)}>
        <Icon />
        <span>{item.name}</span>
        <SyncMark state={state} t={t} />
        <PinMark pinned={pinned} t={t} />
      </button>
      <span className="drivemeta">
        {drivePlace(drive, item.parent, t("drive"))}
      </span>
      <span className="drivemeta">{formatBytes(item.size, lang)}</span>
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

function OfflineBar({ props }: { props: OfflineProps }) {
  const { t, open } = props;

  return (
    <div className="drivebar">
      <nav className="drivecrumbs" aria-label={t("breadcrumb")}>
        <button onClick={() => open(DRIVE_ROOT)}>
          <HardDrive />
          {t("drive")}
        </button>
        <span className="slash">/</span>
        <button aria-current="page">{t("driveOffline")}</button>
      </nav>
    </div>
  );
}

export function DriveOffline(props: OfflineProps) {
  const { drive, step, t, lang, viewRef } = props;
  const [problem, setProblem] = useState("");
  const guard = useGuard(setProblem);

  useFocusOnArrival(step, viewRef);
  const files = useFileOpening(drive, guard);
  const { pins, mode } = usePins(drive);
  const all = driveFiles(drive, lang);
  const states = useFileStates(drive, all);
  const kept = all.filter((item) => !AWAY.includes(states.get(item.id)));
  const pinned = (item: DriveItem) =>
    mode === "marked" && pinOf(drive.pages, pins, item.id) !== null;
  const menus = useViewMenus({
    drive,
    mobile: !!props.mobile,
    title: t("driveOffline"),
    more: [],
    t,
    guard,
  });

  return (
    <article className="driveview" ref={viewRef} data-view={step} tabIndex={-1}>
      {props.mobile ? (
        <PhoneDriveHead
          drive={drive}
          title={t("driveOffline")}
          step={step}
          open={props.open}
          guard={guard}
          t={t}
          lang={lang}
        />
      ) : (
        <OfflineBar props={props} />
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
      {mode === "all" && <p className="drivenote">{t("driveOfflineAll")}</p>}
      {kept.length ? (
        <div className="drivelist" role="list" aria-label={t("driveOffline")}>
          {kept.map((item) => (
            <OfflineRow
              key={item.id}
              item={item}
              state={states.get(item.id)}
              pinned={pinned(item)}
              props={props}
              openFile={files.openFile}
            />
          ))}
        </div>
      ) : (
        <div className="driveempty">
          <Pin />
          <p>{t("driveOfflineEmpty")}</p>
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
