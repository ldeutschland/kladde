import {
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import {
  ClipboardPaste,
  Copy,
  CopyPlus,
  Download,
  Eye,
  FolderInput,
  FolderOpen,
  Pencil,
  Trash2,
  X,
} from "lucide-react";
import type { T } from "../locale/locale";
import { showContextMenu, type MenuEntry } from "../ui/ContextMenu";
import { allowDrop, carriesFiles } from "../ui/dragDrop";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { carriesDrive, draggedIds, startDriveDrag } from "./driveDrag";
import { formatBytes, formatDate } from "./driveFormat";
import { iconOf } from "./driveIcons";
import { stepped, type Layout } from "./driveLayout";
import {
  NOTHING,
  clickMode,
  clicked,
  everything,
  type Selection,
} from "./driveSelection";
import { DriveThumb } from "./DriveThumb";
import { previewKind } from "./previewKinds";

export interface Dropping {
  dropped: (transfer: DataTransfer, target: string | null) => void;
}

export interface ListProps {
  space: string;
  items: DriveItem[];
  layout: Layout;
  large: boolean;
  selection: Selection;
  select: (next: Selection) => void;
  actions: DriveActions;
  receive: Dropping["dropped"];
  resize: (large: boolean) => void;
  t: T;
  lang: string;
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

function organizeEntries(
  ids: string[],
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  return [
    {
      label: t("duplicate"),
      icon: CopyPlus,
      hint: "⌘D",
      run: () => actions.duplicate(ids),
    },
    { label: t("copy"), icon: Copy, hint: "⌘C", run: () => actions.copy(ids) },
    {
      label: t("driveMoveTo"),
      icon: FolderInput,
      run: () => actions.moveTo(ids),
    },
  ];
}

function pasteEntries(
  item: DriveItem,
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  if (item.kind !== "folder" || !actions.copied) return [];

  return [
    {
      label: t("paste"),
      icon: ClipboardPaste,
      run: () => actions.paste(item.id, false),
    },
  ];
}

function itemMenu(item: DriveItem, actions: DriveActions, t: T): MenuEntry[] {
  return [
    ...openEntries(item, actions, t),
    { label: t("rename"), icon: Pencil, run: () => actions.rename(item) },
    "separator",
    ...organizeEntries([item.id], actions, t),
    ...pasteEntries(item, actions, t),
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
    ...organizeEntries(ids, actions, t),
    "separator",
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

function TileCells({ item, space }: { item: DriveItem; space: string }) {
  return (
    <>
      <DriveThumb space={space} item={item} className="drivetilethumb" />
      <span className="drivetilename">{item.name}</span>
    </>
  );
}

function entryKeys(item: DriveItem, actions: DriveActions) {
  return (e: KeyboardEvent<HTMLElement>) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "Enter") actions.rename(item);
    else if (e.key === " " && item.kind === "file") actions.open(item);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
}

function DriveEntry({
  item,
  order,
  props,
}: {
  item: DriveItem;
  order: string[];
  props: ListProps;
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

  return (
    <button
      className={props.layout === "grid" ? "drivetile" : "driverow"}
      role="option"
      aria-selected={chosen}
      aria-label={props.layout === "grid" ? item.name : undefined}
      data-id={item.id}
      data-drop={(item.kind === "folder" && drop.over) || undefined}
      draggable
      onDragStart={(e) => startDriveDrag(e, group)}
      onClick={(e) => {
        e.currentTarget.focus();
        select(clicked(selection, order, item.id, clickMode(e)));
      }}
      onDoubleClick={() => actions.open(item)}
      onKeyDown={entryKeys(item, actions)}
      onContextMenu={menu}
      {...(item.kind === "folder" ? drop.handlers : {})}
    >
      {props.layout === "grid" ? (
        <TileCells item={item} space={props.space} />
      ) : (
        <RowCells item={item} lang={props.lang} />
      )}
    </button>
  );
}

function BulkBar({ props }: { props: ListProps }) {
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

function entriesIn(list: HTMLElement) {
  return [...list.querySelectorAll<HTMLElement>("[data-id]")];
}

function columnsOf(list: HTMLElement) {
  const entries = entriesIn(list);
  const top = entries[0]?.offsetTop;
  const wrapped = entries.findIndex((entry) => entry.offsetTop !== top);

  return wrapped < 0 ? entries.length : wrapped;
}

function focusedId(list: HTMLElement) {
  const active = document.activeElement;

  return active instanceof HTMLElement && list.contains(active)
    ? (active.dataset.id ?? null)
    : null;
}

function moveFocus(
  e: KeyboardEvent<HTMLElement>,
  list: HTMLElement,
  props: ListProps,
  order: string[],
) {
  const from = order.indexOf(focusedId(list) ?? props.selection.anchor ?? "");
  const next = stepped(
    from,
    e.key,
    props.layout,
    columnsOf(list),
    order.length,
  );

  if (next === null) return false;
  const id = order[next];

  props.select(
    clicked(props.selection, order, id, e.shiftKey ? "range" : "only"),
  );
  entriesIn(list)
    .find((entry) => entry.dataset.id === id)
    ?.focus();

  return true;
}

function commandKey(
  e: KeyboardEvent<HTMLElement>,
  list: HTMLElement,
  props: ListProps,
  order: string[],
) {
  const { selection, select, actions, layout } = props;
  const key = e.key.toLowerCase();
  const focused = props.items.find((item) => item.id === focusedId(list));

  if (key === "a") select(everything(order));
  else if (key === "backspace" && selection.ids.length)
    actions.trash(selection.ids);
  else if (key === "arrowdown" && focused) actions.open(focused);
  else if ((key === "=" || key === "+") && layout === "grid")
    props.resize(true);
  else if (key === "-" && layout === "grid") props.resize(false);
  else return false;

  return true;
}

function plainKey(
  e: KeyboardEvent<HTMLElement>,
  list: HTMLElement,
  props: ListProps,
  order: string[],
) {
  if (e.key !== "Escape") return moveFocus(e, list, props, order);
  props.select(NOTHING);

  return true;
}

export function DriveList(props: ListProps) {
  const { items, t } = props;
  const listRef = useRef<HTMLDivElement | null>(null);
  const order = items.map((item) => item.id);
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    const list = listRef.current;

    if (!list) return;
    const handled =
      e.metaKey || e.ctrlKey
        ? commandKey(e, list, props, order)
        : plainKey(e, list, props, order);

    if (handled) e.preventDefault();
  };
  const grid = props.layout === "grid";

  return (
    <>
      <BulkBar props={props} />
      <div
        ref={listRef}
        className={grid ? "drivegrid" : "drivelist"}
        data-large={(grid && props.large) || undefined}
        role="listbox"
        tabIndex={-1}
        aria-multiselectable
        aria-label={t("drive")}
        onKeyDown={keys}
      >
        {!grid && (
          <div className="drivehead" aria-hidden="true">
            <span>{t("name")}</span>
            <span>{t("driveModified")}</span>
            <span>{t("driveSize")}</span>
          </div>
        )}
        {items.map((item) => (
          <DriveEntry key={item.id} item={item} order={order} props={props} />
        ))}
      </div>
    </>
  );
}
