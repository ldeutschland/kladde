import {
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
} from "react";
import { Trash2, X } from "lucide-react";
import type { T } from "../locale/locale";
import { showContextMenu } from "../ui/ContextMenu";
import { allowDrop, carriesFiles } from "../ui/dragDrop";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { carriesDrive, draggedIds, startDriveDrag } from "./driveDrag";
import { formatBytes, formatDate } from "./driveFormat";
import { iconOf } from "./driveIcons";
import type { Layout } from "./driveLayout";
import { commandKey, plainKey, type Typed } from "./driveListKeys";
import { NOTHING, clickMode, clicked, type Selection } from "./driveSelection";
import { DriveThumb } from "./DriveThumb";
import type { FileSync } from "./fileStates";
import { SyncMark } from "./SyncMark";
import { useMarquee } from "./useMarquee";
import { useWindowing, type Windowing } from "./useWindowing";
import { bulkMenu, itemMenu } from "./driveMenus";

export interface Dropping {
  dropped: (transfer: DataTransfer, target: string | null) => void;
}

export interface ListProps {
  space: string;
  items: DriveItem[];
  states: ReadonlyMap<string, FileSync>;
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

interface Cells {
  item: DriveItem;
  state?: FileSync;
  props: ListProps;
}

function RowCells({ item, state, props }: Cells) {
  const Icon = iconOf(item);
  const { lang, t } = props;

  return (
    <>
      <span className="drivename">
        <Icon />
        <span>{item.name}</span>
        <SyncMark state={state} t={t} />
      </span>
      <span className="drivemeta">{formatDate(item.modified, lang)}</span>
      <span className="drivemeta">
        {item.kind === "file" ? formatBytes(item.size, lang) : "—"}
      </span>
    </>
  );
}

function TileCells({ item, state, props }: Cells) {
  return (
    <>
      <DriveThumb space={props.space} item={item} className="drivetilethumb" />
      <span className="drivetilename">
        {item.name}
        <SyncMark state={state} t={props.t} />
      </span>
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
        <TileCells
          item={item}
          state={props.states.get(item.id)}
          props={props}
        />
      ) : (
        <RowCells item={item} state={props.states.get(item.id)} props={props} />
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

interface EntriesProps {
  props: ListProps;
  order: string[];
  windowing: Windowing;
  marquee: ReturnType<typeof useMarquee>;
  entriesRef: RefObject<HTMLDivElement | null>;
}

function spacers(windowing: Windowing, count: number) {
  if (!windowing?.rowHeight) return { before: 0, after: 0 };
  const { span, rowHeight, columns, gap } = windowing;
  const rows = Math.ceil(count / columns);
  const before = span.first * rowHeight - (span.first > 0 ? gap : 0);
  const after = (rows - span.last) * rowHeight - (rows > span.last ? gap : 0);

  return { before: Math.max(0, before), after: Math.max(0, after) };
}

function shownItems(items: DriveItem[], windowing: Windowing) {
  if (!windowing) return items;
  const { span, columns } = windowing;

  return items.slice(span.first * columns, span.last * columns);
}

function Entries({
  props,
  order,
  windowing,
  marquee,
  entriesRef,
}: EntriesProps) {
  const grid = props.layout === "grid";
  const { before, after } = spacers(windowing, props.items.length);
  const { box } = marquee;

  return (
    <div
      ref={entriesRef}
      className={grid ? "drivegrid" : "driveentries"}
      data-large={(grid && props.large) || undefined}
    >
      {before > 0 && (
        <div
          className="drivespacer"
          style={{ height: before }}
          aria-hidden="true"
        />
      )}
      {shownItems(props.items, windowing).map((item) => (
        <DriveEntry key={item.id} item={item} order={order} props={props} />
      ))}
      {after > 0 && (
        <div
          className="drivespacer"
          style={{ height: after }}
          aria-hidden="true"
        />
      )}
      {box && <div className="drivemarquee" style={box} aria-hidden="true" />}
    </div>
  );
}

export function DriveList(props: ListProps) {
  const { items, t } = props;
  const listRef = useRef<HTMLDivElement | null>(null);
  const entriesRef = useRef<HTMLDivElement | null>(null);
  const typed = useRef<Typed>({ text: "", at: 0 });
  const order = items.map((item) => item.id);
  const windowing = useWindowing(
    entriesRef,
    items.length,
    props.layout,
    props.large,
  );
  const marquee = useMarquee(entriesRef, props.selection, props.select);
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    const list = listRef.current;
    const entries = entriesRef.current;

    if (!list || !entries) return;
    const place = { list, entries, windowing, typed: typed.current, order };
    const handled =
      e.metaKey || e.ctrlKey
        ? commandKey(e, place, props)
        : plainKey(e, place, props);

    if (handled) e.preventDefault();
  };
  const grid = props.layout === "grid";

  return (
    <>
      <BulkBar props={props} />
      <div
        ref={listRef}
        className={grid ? "drivegridbox" : "drivelist"}
        role="listbox"
        tabIndex={-1}
        aria-multiselectable
        aria-label={t("drive")}
        onKeyDown={keys}
        {...(grid ? marquee.handlers : {})}
      >
        {!grid && (
          <div className="drivehead" aria-hidden="true">
            <span>{t("name")}</span>
            <span>{t("driveModified")}</span>
            <span>{t("driveSize")}</span>
          </div>
        )}
        <Entries
          props={props}
          order={order}
          windowing={windowing}
          marquee={marquee}
          entriesRef={entriesRef}
        />
      </div>
    </>
  );
}
