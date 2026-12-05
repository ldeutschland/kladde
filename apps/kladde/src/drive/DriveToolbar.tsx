import { Fragment, useEffect, useRef, useState } from "react";
import {
  Cloud,
  CloudOff,
  FolderPlus,
  FolderUp,
  HardDrive,
  Trash2,
  Upload,
} from "lucide-react";
import type { T } from "../locale/locale";
import { treeParent, type Notebook, type Page } from "../notebook/notebook";
import { connectDrive, driveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { useDropTarget, type Dropping } from "./DriveList";
import { DRIVE_ROOT, DRIVE_TRASH, driveStep } from "./driveSteps";
import type { Guard } from "./guard";
import { driveSyncState } from "./useDrive";

const MAX_DEPTH = 64;

export interface ToolbarProps {
  drive: Notebook;
  folder: string | null;
  open: (step: string) => void;
  actions: DriveActions;
  receive: Dropping["dropped"];
  picked: (files: File[], target: string | null) => void;
  newFolder: () => void;
  guard: Guard;
  t: T;
}

function trailOf(drive: Notebook, folder: string | null) {
  const trail: Page[] = [];
  let step = folder ? drive.pages.get(folder) : undefined;

  while (step && trail.length < MAX_DEPTH) {
    trail.unshift(step);
    const parent = treeParent(drive.pages, step);

    step = parent ? drive.pages.get(parent) : undefined;
  }

  return trail;
}

function Crumb({
  target,
  current,
  props,
  children,
}: {
  target: string | null;
  current: boolean;
  props: ToolbarProps;
  children: React.ReactNode;
}) {
  const drop = useDropTarget(target, props.actions, props.receive);

  return (
    <button
      aria-current={current ? "page" : undefined}
      data-drop={drop.over || undefined}
      onClick={() => props.open(target ? driveStep(target) : DRIVE_ROOT)}
      {...drop.handlers}
    >
      {children}
    </button>
  );
}

function DriveCrumbs(props: ToolbarProps) {
  const { drive, folder, t } = props;

  return (
    <nav className="drivecrumbs" aria-label={t("breadcrumb")}>
      <Crumb target={null} current={!folder} props={props}>
        <HardDrive />
        {t("drive")}
      </Crumb>
      {trailOf(drive, folder).map((page) => (
        <Fragment key={page.id}>
          <span className="slash">/</span>
          <Crumb target={page.id} current={page.id === folder} props={props}>
            {driveItem(page)?.name}
          </Crumb>
        </Fragment>
      ))}
    </nav>
  );
}

function SyncState({
  drive,
  t,
  guard,
}: {
  drive: Notebook;
  t: T;
  guard: Guard;
}) {
  const [state, setState] = useState("none");
  const [round, setRound] = useState(0);

  useEffect(() => {
    let live = true;

    driveSyncState(drive).then((next) => live && setState(next));

    return () => {
      live = false;
    };
  }, [drive, round]);

  if (state === "none") return null;
  if (state === "synced")
    return (
      <span className="drivesync" title={t("driveSynced")}>
        <Cloud />
      </span>
    );

  return (
    <button
      className="drivesync"
      title={t("driveOnlyHere")}
      onClick={() =>
        guard(() => connectDrive(drive).then(() => setRound((n) => n + 1)))
      }
    >
      <CloudOff />
      {t("sync")}
    </button>
  );
}

function PickButton({
  label,
  icon,
  folder,
  className,
  pick,
}: {
  label: string;
  icon: React.ReactNode;
  folder: boolean;
  className?: string;
  pick: (files: File[]) => void;
}) {
  const input = useRef<HTMLInputElement | null>(null);

  return (
    <>
      <button
        className={className}
        title={label}
        onClick={() => input.current?.click()}
      >
        {icon}
        {!folder && label}
      </button>
      <input
        ref={(element) => {
          input.current = element;
          if (folder) element?.setAttribute("webkitdirectory", "");
        }}
        type="file"
        multiple
        aria-label={label}
        className="hidden"
        tabIndex={-1}
        onChange={(e) => {
          pick(Array.from(e.currentTarget.files ?? []));
          e.currentTarget.value = "";
        }}
      />
    </>
  );
}

export function DriveToolbar(props: ToolbarProps) {
  const { drive, folder, t, guard } = props;
  const pick = (files: File[]) => props.picked(files, folder);

  return (
    <div className="drivebar">
      <DriveCrumbs {...props} />
      <SyncState drive={drive} t={t} guard={guard} />
      <button
        aria-label={t("driveTrashTitle")}
        title={t("driveTrashTitle")}
        onClick={() => props.open(DRIVE_TRASH)}
      >
        <Trash2 />
      </button>
      <button onClick={props.newFolder}>
        <FolderPlus />
        {t("newFolder")}
      </button>
      <PickButton
        label={t("driveUploadFolder")}
        icon={<FolderUp />}
        folder
        pick={pick}
      />
      <PickButton
        label={t("upload")}
        icon={<Upload />}
        folder={false}
        className="driveupload"
        pick={pick}
      />
    </div>
  );
}
