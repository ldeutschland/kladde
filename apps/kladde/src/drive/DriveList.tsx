import {
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { Download, Eye, FolderOpen, Pencil, Trash2, X } from "lucide-react";
import type { T } from "../locale/locale";
import { showContextMenu, type MenuEntry } from "../ui/ContextMenu";
import { allowDrop, carriesFiles } from "../ui/dragDrop";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { carriesDrive, draggedIds, startDriveDrag } from "./driveDrag";
import { formatBytes, formatDate } from "./driveFormat";
import { iconOf } from "./driveIcons";
import {
  NOTHING,
  clickMode,
  clicked,
  everything,
  stillShown,
  type Selection,
} from "./driveSelection";
import { previewKind } from "./previewKinds";

export interface Dropping {
  dropped: (transfer: DataTransfer, target: string | null) => void;
}

interface ListProps {
  items: DriveItem[];
  actions: DriveActions;
  receive: Dropping["dropped"];
  t: T;
  lang: string;
}

interface Selecting {
  selection: Selection;
  select: (next: Selection) => void;
}

function openEntries(
  item: DriveItem,
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  if (item.kind === "folder")
    return [
      { label: t("open"), icon: FolderOpen, run: () => actions.open(item) },
    ];
  const preview: MenuEntry[] = previewKind(item)
    ? [{ label: t("preview"), icon: Eye, run: () => actions.open(item) }]
    : [];

  return [
    ...preview,
    {
      label: t("downloadFile"),
      icon: Download,
      run: () => actions.download(item),
    },
  ];
}

function itemMenu(item: DriveItem, actions: DriveActions, t: T): MenuEntry[] {
  return [
    ...openEntries(item, actions, t),
    { label: t("rename"), icon: Pencil, run: () => actions.rename(item) },
    "separator",
    {
      label: t("toTrash"),
      icon: Trash2,
      danger: true,
      run: () => actions.trash([item.id]),
    },
  ];
}

function bulkMenu(ids: string[], actions: DriveActions, t: T): MenuEntry[] {
  return [
    {
      label: t("driveTrashSelected").replace("{count}", String(ids.length)),
      icon: Trash2,
      danger: true,
      run: () => actions.trash(ids),
    },
  ];
}

export function useDropTarget(
  target: string | null,
  actions: DriveActions,
  receive: Dropping["dropped"],
) {
  const [over, setOver] = useState(false);

  return {
    over,
    handlers: {
      onDragOver: (e: DragEvent) => {
        if (!carriesDrive(e) && !carriesFiles(e)) return;
        e.stopPropagation();
        allowDrop(e, carriesDrive(e) ? "move" : "copy");
        setOver(true);
      },
      onDragLeave: () => setOver(false),
      onDrop: (e: DragEvent) => {
        setOver(false);
        if (!carriesDrive(e) && !carriesFiles(e)) return;
        e.preventDefault();
        e.stopPropagation();
        if (carriesDrive(e)) actions.move(draggedIds(e), target);
        else receive(e.dataTransfer, target);
      },
    },
  };
}

function RowCells({ item, lang }: { item: DriveItem; lang: string }) {
  const Icon = iconOf(item);

  return (
    <>
      <span className="drivename">
        <Icon />
        <span>{item.name}</span>
      </span>
      <span className="drivemeta">{formatDate(item.modified, lang)}</span>
      <span className="drivemeta">
        {item.kind === "file" ? formatBytes(item.size, lang) : "—"}
      </span>
    </>
  );
}

function DriveRow({
  item,
  order,
  props,
}: {
  item: DriveItem;
  order: string[];
  props: ListProps & Selecting;
}) {
  const { selection, select, actions, t } = props;
  const chosen = selection.ids.includes(item.id);
  const group = chosen && selection.ids.length > 1 ? selection.ids : [item.id];
  const drop = useDropTarget(item.id, actions, props.receive);
  const menu = (e: MouseEvent<HTMLElement>) => {
    if (!chosen) select(clicked(selection, order, item.id, "only"));
    showContextMenu(
      e,
      group.length > 1
        ? bulkMenu(group, actions, t)
        : itemMenu(item, actions, t),
    );
  };
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "Enter" && !(e.key === " " && item.kind === "file")) return;
    e.preventDefault();
    actions.open(item);
  };

  return (
    <button
      className="driverow"
      role="option"
      aria-selected={chosen}
      data-drop={(item.kind === "folder" && drop.over) || undefined}
      draggable
      onDragStart={(e) => startDriveDrag(e, group)}
      onClick={(e) => {
        e.currentTarget.focus();
        select(clicked(selection, order, item.id, clickMode(e)));
      }}
      onDoubleClick={() => actions.open(item)}
      onKeyDown={keys}
      onContextMenu={menu}
      {...(item.kind === "folder" ? drop.handlers : {})}
    >
      <RowCells item={item} lang={props.lang} />
    </button>
  );
}

function BulkBar({ props }: { props: ListProps & Selecting }) {
  const { selection, select, actions, t } = props;

  if (selection.ids.length < 2) return null;
  const label = t("driveSelected").replace(
    "{count}",
    String(selection.ids.length),
  );

  return (
    <div className="drivebulk" role="toolbar" aria-label={label}>
      <span>{label}</span>
      <button className="danger" onClick={() => actions.trash(selection.ids)}>
        <Trash2 />
        {t("toTrash")}
      </button>
      <button
        aria-label={t("clearSelection")}
        title={t("clearSelection")}
        onClick={() => select(NOTHING)}
      >
        <X />
      </button>
    </div>
  );
}

export function DriveList(listed: ListProps) {
  const { items, actions, t } = listed;
  const order = items.map((item) => item.id);
  const [chosen, select] = useState(NOTHING);
  const selection = stillShown(chosen, order);
  const props = { ...listed, selection, select };
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    const command = e.metaKey || e.ctrlKey;

    if (command && e.key.toLowerCase() === "a") select(everything(order));
    else if (e.key === "Escape") select(NOTHING);
    else if (command && e.key === "Backspace" && selection.ids.length)
      actions.trash(selection.ids);
    else return;
    e.preventDefault();
  };

  return (
    <>
      <BulkBar props={props} />
      <div
        className="drivelist"
        role="listbox"
        aria-multiselectable
        aria-label={t("drive")}
        onKeyDown={keys}
      >
        <div className="drivehead" aria-hidden="true">
          <span>{t("name")}</span>
          <span>{t("driveModified")}</span>
          <span>{t("driveSize")}</span>
        </div>
        {items.map((item) => (
          <DriveRow key={item.id} item={item} order={order} props={props} />
        ))}
      </div>
    </>
  );
}
