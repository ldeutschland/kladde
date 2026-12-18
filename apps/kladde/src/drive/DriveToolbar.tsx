import { Fragment, useEffect, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  CloudOff,
  CopyPlus,
  Ellipsis,
  FolderInput,
  FolderPlus,
  FolderUp,
  HardDrive,
  Info,
  LayoutGrid,
  Rows3,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import type { T, Word } from "../locale/locale";
import type { Ask } from "../ui/dialog";
import { Select } from "../ui/Select";
import { formatBytes } from "./driveFormat";
import type { Notebook } from "../notebook/notebook";
import { connectDrive, driveItem, folderTrail } from "./drive";
import { bulkMenu, showMenuBelow } from "./driveMenus";
import { DriveSections } from "./DriveSections";
import type { DriveActions } from "./driveActions";
import {
  SORT_KEYS,
  type Layout,
  type SortKey,
  type ViewSettings,
} from "./driveLayout";
import { useDropTarget, type Dropping } from "./DriveList";
import { DriveSearchField, type DriveSearchState } from "./DriveSearch";
import { DRIVE_ROOT, driveStep } from "./driveSteps";
import type { Guard } from "./guard";
import { TransfersButton } from "./TransfersPanel";
import { IndexingPill } from "./DriveIndexing";
import type { NativePick, PickSource } from "./nativePicking";
import { driveSyncState } from "./useDrive";
import { DriveSyncIcon } from "./DriveSyncBadge";

export interface ToolbarProps {
  drive: Notebook;
  folder: string | null;
  open: (step: string) => void;
  actions: DriveActions;
  receive: Dropping["dropped"];
  picked: (files: File[], target: string | null) => void;
  nativePick: (source: PickSource) => NativePick | null;
  newFolder: () => void;
  view: ViewSettings;
  changeView: (next: Partial<ViewSettings>) => void;
  inspecting: boolean;
  inspect: () => void;
  search: DriveSearchState;
  chosen: string[];
  clearSelection: () => void;
  below: React.ReactNode;
  ask: Ask;
  guard: Guard;
  t: T;
  lang: string;
}

const SORT_LABELS: Record<SortKey, Word> = {
  name: "name",
  modified: "driveModified",
  size: "driveSize",
  kind: "driveKind",
};

const LAYOUT_CHOICES: [Layout, Word, typeof Rows3][] = [
  ["list", "list", Rows3],
  ["grid", "driveGrid", LayoutGrid],
];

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
      {folderTrail(drive, folder).map((page) => (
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

function driveBytes(drive: Notebook) {
  return [...drive.pages.values()].reduce(
    (sum, page) =>
      page.kind === "file" && !page.archived
        ? sum + (driveItem(page)?.size ?? 0)
        : sum,
    0,
  );
}

function SyncState({ drive, ask, t, lang, guard }: ToolbarProps) {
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
    return <DriveSyncIcon drive={drive.id} t={t} guard={guard} />;

  return (
    <button
      className="drivesync"
      title={t("driveOnlyHere")}
      onClick={() =>
        guard(async () => {
          const size = formatBytes(driveBytes(drive), lang);
          const wanted = await ask(t("driveSyncQuestion"), undefined, {
            detail: t("driveSyncDetail").replace("{size}", size),
            action: t("sync"),
          });

          if (!wanted) return;
          await connectDrive(drive);
          setRound((n) => n + 1);
        })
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
  native,
}: {
  label: string;
  icon: React.ReactNode;
  folder: boolean;
  className?: string;
  pick: (files: File[]) => void;
  native: (() => void) | null;
}) {
  const input = useRef<HTMLInputElement | null>(null);

  return (
    <>
      <button
        className={className}
        title={label}
        aria-label={folder ? label : undefined}
        onClick={() => (native ? native() : input.current?.click())}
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

function LayoutSwitch({ view, changeView, t }: ToolbarProps) {
  return (
    <div className="drivesegment" role="group" aria-label={t("driveShowAs")}>
      {LAYOUT_CHOICES.map(([layout, word, Icon]) => (
        <button
          key={layout}
          aria-label={t(word)}
          title={t(word)}
          aria-pressed={view.layout === layout}
          onClick={() => changeView({ layout })}
        >
          <Icon />
        </button>
      ))}
    </div>
  );
}

function SortControls({ view, changeView, t }: ToolbarProps) {
  const direction = view.descending ? t("descending") : t("ascending");
  const choices = SORT_KEYS.map((key) => ({
    value: key,
    label: t(SORT_LABELS[key]),
  }));

  return (
    <>
      <Select
        label={t("sort")}
        value={view.sort}
        choices={choices}
        className="drivesort"
        change={(value) => {
          const sort = SORT_KEYS.find((key) => key === value);

          if (sort) changeView({ sort });
        }}
      />
      <button
        aria-label={direction}
        title={direction}
        onClick={() => changeView({ descending: !view.descending })}
      >
        {view.descending ? <ArrowDown /> : <ArrowUp />}
      </button>
    </>
  );
}

function ViewControls(props: ToolbarProps) {
  const { t } = props;

  return (
    <div className="driveviewcontrols">
      <LayoutSwitch {...props} />
      <SortControls {...props} />
      <button
        aria-label={t("driveInfo")}
        title={t("driveInfo") + " (⌘I)"}
        aria-pressed={props.inspecting}
        onClick={props.inspect}
      >
        <Info />
      </button>
    </div>
  );
}

function DriveTools(props: ToolbarProps) {
  const { folder, t, nativePick } = props;
  const pick = (files: File[]) => props.picked(files, folder);
  const nativeInto = (source: PickSource) => {
    const chosen = nativePick(source);

    return chosen && (() => chosen(folder));
  };

  return (
    <div className="drivetools">
      <ViewControls {...props} />
      <button className="drivenewfolder" onClick={props.newFolder}>
        <FolderPlus />
        {t("newFolder")}
      </button>
      <PickButton
        label={t("driveUploadFolder")}
        icon={<FolderUp />}
        folder
        pick={pick}
        native={nativeInto("folders")}
      />
      <PickButton
        label={t("upload")}
        icon={<Upload />}
        folder={false}
        className="driveupload"
        pick={pick}
        native={nativeInto("files")}
      />
    </div>
  );
}

function SelectionTools({ actions, chosen, clearSelection, t }: ToolbarProps) {
  const label = t("driveSelected").replace("{count}", String(chosen.length));

  return (
    <div className="driveselection" role="toolbar" aria-label={label}>
      <span className="driveselectioncount">{label}</span>
      <button onClick={() => actions.moveTo(chosen)}>
        <FolderInput />
        {t("driveMoveTo")}
      </button>
      <button onClick={() => actions.duplicate(chosen)}>
        <CopyPlus />
        {t("duplicate")}
      </button>
      <button className="danger" onClick={() => actions.trash(chosen)}>
        <Trash2 />
        {t("toTrash")}
      </button>
      <button
        aria-label={t("driveMoreSelected")}
        title={t("driveMoreSelected")}
        onClick={(e) =>
          showMenuBelow(e.currentTarget, bulkMenu(chosen, actions, t))
        }
      >
        <Ellipsis />
      </button>
      <button
        className="driveselectionclear"
        aria-label={t("clearSelection")}
        title={t("clearSelection")}
        onClick={clearSelection}
      >
        <X />
      </button>
    </div>
  );
}

function DriveStatus(props: ToolbarProps) {
  const { drive, guard, t, lang } = props;

  return (
    <div className="drivestatus">
      <SyncState {...props} />
      <IndexingPill space={drive.id} className="driveindexing" t={t} />
      <TransfersButton drive={drive} guard={guard} t={t} lang={lang} />
    </div>
  );
}

export function DriveToolbar(props: ToolbarProps) {
  const selecting = props.chosen.length > 1;

  return (
    <div className="drivebar">
      <div className="drivebarline">
        <DriveCrumbs {...props} />
        <DriveSearchField search={props.search} t={props.t} />
        <DriveStatus {...props} />
      </div>
      <div className="drivebarline drivetoolline">
        <div className="drivetoolset" inert={selecting}>
          <DriveSections current={DRIVE_ROOT} open={props.open} t={props.t} />
          <DriveTools {...props} />
        </div>
        {selecting && <SelectionTools {...props} />}
      </div>
      {props.below}
    </div>
  );
}
