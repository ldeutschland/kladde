import {
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
} from "react";
import { Ellipsis } from "lucide-react";
import type { T } from "../locale/locale";
import { showContextMenu, type MenuEntry } from "../ui/ContextMenu";
import { allowDrop, carriesFiles } from "../ui/dragDrop";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { carriesDrive, draggedIds, startDriveDrag } from "./driveDrag";
import { formatBytes, formatDate, relativeDay } from "./driveFormat";
import { iconOf } from "./driveIcons";
import type { Layout } from "./driveLayout";
import { commandKey, plainKey, type Typed } from "./driveListKeys";
import { clickMode, clicked, type Selection } from "./driveSelection";
import { DriveThumb } from "./DriveThumb";
import type { FileSync } from "./fileStates";
import { ConflictMark, PinMark, SyncMark, syncWord } from "./SyncMark";
import { useMarquee } from "./useMarquee";
import { useRowGestures, type OpenRow } from "./useRowGestures";
import { ACTION_WIDTH } from "./swiping";
import { useWindowing, type Windowing } from "./useWindowing";
import { bulkMenu, itemMenu, showMenuBelow } from "./driveMenus";

const MENU_INSET = 16;
const PINCH_GROW = 1.15;
const PINCH_SHRINK = 0.87;

export interface Dropping {
  dropped: (transfer: DataTransfer, target: string | null) => void;
}

export interface ListProps {
  space: string;
  items: DriveItem[];
  states: ReadonlyMap<string, FileSync>;
  conflicts?: ReadonlySet<string>;
  layout: Layout;
  large: boolean;
  selection: Selection;
  select: (next: Selection) => void;
  actions: DriveActions;
  receive: Dropping["dropped"];
  resize: (large: boolean) => void;
  mobile?: boolean;
  selecting?: boolean;
  hold?: (item: DriveItem) => void;
  t: T;
  lang: string;
}

interface Swiping {
  open: OpenRow | null;
  setOpen: (open: OpenRow | null) => void;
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

function singleFile(e: DragEvent) {
  const items = Array.from(e.dataTransfer?.items ?? []);

  return !carriesDrive(e) && items.length === 1 && items[0].kind === "file";
}

function droppedFile(e: DragEvent) {
  const entry = e.dataTransfer.items[0]?.webkitGetAsEntry?.();

  return entry?.isDirectory ? null : (e.dataTransfer.files[0] ?? null);
}

export function useVersionDrop(item: DriveItem, actions: DriveActions) {
  const [over, setOver] = useState(false);

  return {
    over,
    handlers: {
      onDragOver: (e: DragEvent) => {
        if (!singleFile(e)) return;
        e.stopPropagation();
        allowDrop(e, "copy");
        setOver(true);
      },
      onDragLeave: () => setOver(false),
      onDrop: (e: DragEvent) => {
        setOver(false);
        const file = singleFile(e) ? droppedFile(e) : null;

        if (!file) return;
        e.preventDefault();
        e.stopPropagation();
        actions.versionFrom(item, file);
      },
    },
  };
}

interface Cells {
  item: DriveItem;
  state?: FileSync;
  props: ListProps;
}

function pinned(item: DriveItem, props: ListProps) {
  return !props.actions.keepsAll && props.actions.pinState(item.id) !== null;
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
        <PinMark pinned={pinned(item, props)} t={t} />
        <ConflictMark conflict={props.conflicts?.has(item.id)} t={t} />
      </span>
      <span className="drivemeta">{formatDate(item.modified, lang)}</span>
      <span className="drivemeta">
        {item.kind === "file" ? formatBytes(item.size, lang) : "—"}
      </span>
    </>
  );
}

function phoneDetail(item: DriveItem, lang: string) {
  const day = relativeDay(item.modified, Date.now(), lang);

  if (item.kind !== "file") return day;

  return [formatBytes(item.size, lang), day].filter(Boolean).join(" · ");
}

function PhoneRowCells({ item, state, props }: Cells) {
  return (
    <>
      <DriveThumb space={props.space} item={item} className="drivephonethumb" />
      <span className="drivephonetext">
        <span className="drivephonename">{item.name}</span>
        <small>{phoneDetail(item, props.lang)}</small>
      </span>
      <SyncMark state={state} t={props.t} />
      <PinMark pinned={pinned(item, props)} t={props.t} />
      <ConflictMark conflict={props.conflicts?.has(item.id)} t={props.t} />
    </>
  );
}

function EntryCells({ item, props }: { item: DriveItem; props: ListProps }) {
  const state = props.states.get(item.id);

  if (props.layout === "grid")
    return <TileCells item={item} state={state} props={props} />;
  if (props.mobile)
    return <PhoneRowCells item={item} state={state} props={props} />;

  return <RowCells item={item} state={state} props={props} />;
}

function TileCells({ item, state, props }: Cells) {
  return (
    <>
      <DriveThumb space={props.space} item={item} className="drivetilethumb" />
      <span className="drivetilename">
        {item.name}
        <SyncMark state={state} t={props.t} />
        <PinMark pinned={pinned(item, props)} t={props.t} />
        <ConflictMark conflict={props.conflicts?.has(item.id)} t={props.t} />
      </span>
    </>
  );
}

function menuKey(e: KeyboardEvent<HTMLElement>) {
  return e.key === "ContextMenu" || (e.shiftKey && e.key === "F10");
}

function menuAtEntry(e: KeyboardEvent<HTMLElement>, entries: MenuEntry[]) {
  const box = e.currentTarget.getBoundingClientRect();

  e.stopPropagation();
  showContextMenu(
    {
      clientX: box.left + MENU_INSET,
      clientY: box.bottom,
      preventDefault: () => e.preventDefault(),
    },
    entries,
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

function phoneTap(item: DriveItem, props: ListProps) {
  const { selection, select, actions } = props;

  if (!props.selecting) return actions.open(item);
  select(clicked(selection, [], item.id, "toggle"));
}

function SelectMark({ chosen }: { chosen: boolean }) {
  return <span className="drivecheck" data-checked={chosen || undefined} />;
}

function PhoneEntry({
  item,
  props,
  swiping,
  place,
}: {
  item: DriveItem;
  props: ListProps;
  swiping: Swiping;
  place: Place;
}) {
  const { actions, t, selecting } = props;
  const chosen = props.selection.ids.includes(item.id);
  const pin = actions.pinState(item.id);
  const leading = !selecting && !actions.keepsAll && pin !== "inherited";
  const fixed = actions.fixed(item.id);
  const trailing = fixed ? ACTION_WIDTH : ACTION_WIDTH * 2;
  const reach = {
    leading: leading ? ACTION_WIDTH : 0,
    trailing: selecting ? 0 : trailing,
  };
  const gestures = useRowGestures({
    id: item.id,
    reach,
    ...swiping,
    hold: () => props.hold?.(item),
  });
  const act = (run: () => void) => () => {
    gestures.close();
    run();
  };

  const closed = !gestures.offset;

  return (
    <div
      className="driveswipe"
      role="presentation"
      data-open={gestures.offset ? true : undefined}
    >
      {leading && (
        <span
          className="driveswipeleading"
          inert={closed}
          aria-hidden={closed || undefined}
        >
          <button onClick={act(() => actions.keepOffline([item.id], !pin))}>
            {t(pin ? "driveStopOfflineShort" : "offline")}
          </button>
        </span>
      )}
      <span
        className="driveswipetrailing"
        inert={closed}
        aria-hidden={closed || undefined}
      >
        <button onClick={act(() => props.hold?.(item))}>
          {t("driveMoreShort")}
        </button>
        {!fixed && (
          <button
            className="danger"
            onClick={act(() => actions.trash([item.id]))}
          >
            {t("delete")}
          </button>
        )}
      </span>
      <button
        className="driverow"
        role="option"
        aria-selected={chosen}
        {...placeProps(place)}
        data-id={item.id}
        style={{ transform: `translateX(${gestures.offset}px)` }}
        {...gestures.handlers}
        onClick={() => {
          if (gestures.consumed()) return;
          if (gestures.offset) return gestures.close();
          phoneTap(item, props);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          props.hold?.(item);
        }}
      >
        {selecting && <SelectMark chosen={chosen} />}
        <PhoneRowCells
          item={item}
          state={props.states.get(item.id)}
          props={props}
        />
      </button>
    </div>
  );
}

interface Place {
  stop: boolean;
  position: number;
  count: number;
}

function placeProps(place: Place) {
  return {
    tabIndex: place.stop ? 0 : -1,
    "aria-posinset": place.position,
    "aria-setsize": place.count,
  };
}

function tileLabel(item: DriveItem, props: ListProps) {
  const { t } = props;
  const words = [
    item.name,
    syncWord(props.states.get(item.id), t),
    pinned(item, props) ? t("driveOffline") : "",
    props.conflicts?.has(item.id) ? t("driveConflictMark") : "",
  ];

  return words.filter(Boolean).join(", ");
}

function ItemMore({
  item,
  open,
  t,
}: {
  item: DriveItem;
  open: (target: HTMLElement) => void;
  t: T;
}) {
  const label = t("driveItemActions").replace("{name}", item.name);

  return (
    <button
      className="driveitemmore"
      tabIndex={-1}
      aria-hidden="true"
      title={label}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => open(e.currentTarget)}
    >
      <Ellipsis />
    </button>
  );
}

interface EntryMenu {
  chosen: boolean;
  group: string[];
  entries: () => MenuEntry[];
  chooseOnly: () => void;
}

function entryMenu(item: DriveItem, order: string[], props: ListProps) {
  const { selection, select, actions, t } = props;
  const chosen = selection.ids.includes(item.id);
  const group = chosen && selection.ids.length > 1 ? selection.ids : [item.id];

  return {
    chosen,
    group,
    entries: () =>
      group.length > 1
        ? bulkMenu(group, actions, t)
        : itemMenu(item, actions, t),
    chooseOnly: () => {
      if (!chosen) select(clicked(selection, order, item.id, "only"));
    },
  };
}

function entryEvents(
  item: DriveItem,
  order: string[],
  props: ListProps,
  gestures: ReturnType<typeof useRowGestures>,
  menu: EntryMenu,
) {
  const { selection, select, actions } = props;

  return {
    onClick: (e: MouseEvent<HTMLElement>) => {
      if (props.mobile && gestures.consumed()) return;
      if (props.mobile) return phoneTap(item, props);
      e.currentTarget.focus();
      select(clicked(selection, order, item.id, clickMode(e)));
    },
    onDoubleClick: () => actions.open(item),
    onKeyDown: (e: KeyboardEvent<HTMLElement>) => {
      if (!menuKey(e)) return entryKeys(item, actions)(e);
      menu.chooseOnly();
      menuAtEntry(e, menu.entries());
    },
    onContextMenu: (e: MouseEvent<HTMLElement>) => {
      e.preventDefault();
      if (props.mobile) return props.hold?.(item);
      menu.chooseOnly();
      showContextMenu(e, menu.entries());
    },
  };
}

interface EntryProps {
  item: DriveItem;
  order: string[];
  props: ListProps;
  swiping: Swiping;
  place: Place;
}

function EntryButton({
  item,
  order,
  props,
  swiping,
  place,
  menu,
}: EntryProps & { menu: EntryMenu }) {
  const gestures = useRowGestures({
    id: item.id,
    reach: { leading: 0, trailing: 0 },
    ...swiping,
    hold: () => props.hold?.(item),
  });
  const drop = useDropTarget(item.id, props.actions, props.receive);
  const version = useVersionDrop(item, props.actions);
  const target = item.kind === "folder" ? drop : version;
  const grid = props.layout === "grid";

  return (
    <button
      className={grid ? "drivetile" : "driverow"}
      role="option"
      aria-selected={menu.chosen}
      aria-label={grid ? tileLabel(item, props) : undefined}
      {...placeProps(place)}
      data-id={item.id}
      data-drop={target.over || undefined}
      draggable={!props.mobile}
      onDragStart={(e) => startDriveDrag(e, menu.group)}
      {...(props.mobile ? gestures.handlers : {})}
      {...entryEvents(item, order, props, gestures, menu)}
      {...(item.kind === "folder" || !props.mobile ? target.handlers : {})}
    >
      {props.selecting && <SelectMark chosen={menu.chosen} />}
      <EntryCells item={item} props={props} />
    </button>
  );
}

function DriveEntry(entry: EntryProps) {
  const { item, order, props } = entry;
  const menu = entryMenu(item, order, props);

  if (props.mobile) return <EntryButton {...entry} menu={menu} />;

  return (
    <div className="driveentry" role="presentation">
      <EntryButton {...entry} menu={menu} />
      <ItemMore
        item={item}
        t={props.t}
        open={(anchor) => {
          menu.chooseOnly();
          showMenuBelow(anchor, menu.entries());
        }}
      />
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

function shownStart(windowing: Windowing) {
  return windowing ? windowing.span.first * windowing.columns : 0;
}

function shownItems(items: DriveItem[], windowing: Windowing) {
  if (!windowing) return items;
  const { span, columns } = windowing;

  return items.slice(span.first * columns, span.last * columns);
}

function tabStop(selection: Selection, order: string[]) {
  const chosen = [selection.anchor, ...selection.ids].find(
    (id) => id && order.includes(id),
  );

  return chosen ?? order[0] ?? null;
}

function Entries({
  props,
  order,
  windowing,
  marquee,
  entriesRef,
  swiping,
}: EntriesProps & { swiping: Swiping }) {
  const grid = props.layout === "grid";
  const { before, after } = spacers(windowing, props.items.length);
  const { box } = marquee;
  const stop = tabStop(props.selection, order);
  const start = shownStart(windowing);
  const placeOf = (item: DriveItem, index: number) => ({
    stop: item.id === stop,
    position: start + index + 1,
    count: props.items.length,
  });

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
      {shownItems(props.items, windowing).map((item, index) =>
        props.mobile && !grid ? (
          <PhoneEntry
            key={item.id}
            item={item}
            props={props}
            swiping={swiping}
            place={placeOf(item, index)}
          />
        ) : (
          <DriveEntry
            key={item.id}
            item={item}
            order={order}
            props={props}
            swiping={swiping}
            place={placeOf(item, index)}
          />
        ),
      )}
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
  const [open, setOpen] = useState<OpenRow | null>(null);
  const resize = props.resize;
  const pinching = !!props.mobile && props.layout === "grid";

  useEffect(() => {
    const list = listRef.current;

    if (!pinching || !list) return;

    const ended = (e: Event) => {
      const scale = (e as Event & { scale?: number }).scale ?? 1;

      if (scale > PINCH_GROW) resize(true);
      else if (scale < PINCH_SHRINK) resize(false);
    };

    list.addEventListener("gestureend", ended);

    return () => list.removeEventListener("gestureend", ended);
  }, [pinching, resize]);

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
      <div
        ref={listRef}
        className={grid ? "drivegridbox" : "drivelist"}
        role="listbox"
        tabIndex={-1}
        aria-multiselectable
        aria-label={t("drive")}
        onKeyDown={keys}
        {...(grid && !props.mobile ? marquee.handlers : {})}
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
          swiping={{ open, setOpen }}
        />
      </div>
    </>
  );
}
