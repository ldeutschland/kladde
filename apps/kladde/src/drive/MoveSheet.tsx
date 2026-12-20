import {
  Fragment,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type RefObject,
} from "react";
import {
  ChevronRight,
  Folder,
  FolderPlus,
  HardDrive,
  Search,
} from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { Panel, type Ask } from "../ui/dialog";
import { createFolder, driveItem, folderName, folderTrail } from "./drive";
import { folderIndex } from "./folderIndex";
import {
  fitsInto,
  homeOf,
  matchingRows,
  targetRows,
  trailOf,
  type Target,
  type TargetRow,
} from "./moveTargets";
import type { Guard } from "./guard";

interface SheetProps {
  drive: Notebook;
  ids: string[];
  start: Target;
  mobile?: boolean;
  ask: Ask;
  guard: Guard;
  t: T;
  lang: string;
  move: (target: Target) => void;
  close: () => void;
}

interface TreeControl {
  rows: TargetRow[];
  chosen: Target;
  home: Target | undefined;
  select: (target: Target) => void;
  open: (target: Target) => void;
  toggle: (id: string) => void;
  commit: (target: Target) => void;
  find: () => void;
  t: T;
}

type ChosenRef = RefObject<HTMLDivElement | null>;

function liveTarget(drive: Notebook, target: Target): Target {
  const page = target ? drive.pages.get(target) : undefined;

  return page?.kind === "folder" && !page.archived ? target : null;
}

function firstTarget(drive: Notebook, ids: string[], start: Target) {
  const home = homeOf(drive, ids);

  return home === undefined ? start : home;
}

function useTargets(drive: Notebook, ids: string[], start: Target) {
  const [chosen, setChosen] = useState(() => firstTarget(drive, ids, start));
  const [expanded, setExpanded] = useState(
    () => new Set(trailOf(drive, firstTarget(drive, ids, start))),
  );
  const reveal = (target: Target) =>
    setExpanded((now) => new Set([...now, ...trailOf(drive, target)]));
  const toggle = (id: string) => {
    const closing = expanded.has(id);
    const next = new Set(expanded);

    if (closing) next.delete(id);
    else next.add(id);
    setExpanded(next);
    if (closing && trailOf(drive, chosen).includes(id)) setChosen(id);
  };

  return {
    chosen: liveTarget(drive, chosen),
    expanded,
    select: setChosen,
    open: (target: Target) => {
      setChosen(target);
      reveal(target);
    },
    reveal,
    toggle,
  };
}

function usableFrom(rows: TargetRow[], from: number, step: 1 | -1) {
  for (let at = from; at >= 0 && at < rows.length; at += step)
    if (!rows[at].moving) return at;

  return -1;
}

function parentIndex(rows: TargetRow[], at: number) {
  for (let above = at - 1; above >= 0; above -= 1)
    if (rows[above].depth < rows[at].depth) return above;

  return -1;
}

function sideways(right: boolean, at: number, tree: TreeControl) {
  const { rows } = tree;
  const row = rows[at];
  const below = rows[at + 1];

  if (row.id && row.expandable && row.expanded !== right) {
    tree.toggle(row.id);

    return at;
  }

  if (!right) return parentIndex(rows, at);

  return below && below.depth > row.depth ? usableFrom(rows, at + 1, 1) : at;
}

function steppedIndex(key: string, at: number, tree: TreeControl) {
  const { rows } = tree;

  if (key === "ArrowDown") return usableFrom(rows, at + 1, 1);
  if (key === "ArrowUp") return usableFrom(rows, at - 1, -1);
  if (key === "Home") return usableFrom(rows, 0, 1);
  if (key === "End") return usableFrom(rows, rows.length - 1, -1);
  if (key === "ArrowRight") return sideways(true, at, tree);
  if (key === "ArrowLeft") return sideways(false, at, tree);

  return null;
}

function typedLetter(e: KeyboardEvent<HTMLElement>) {
  const plain = !e.metaKey && !e.ctrlKey && !e.altKey;

  return plain && e.key.length === 1 && e.key !== " ";
}

function rowAt(tree: HTMLElement | null, index: number) {
  return tree?.querySelector<HTMLElement>(`[data-row="${index}"]`) ?? null;
}

function treeKeys(tree: TreeControl) {
  return (e: KeyboardEvent<HTMLElement>) => {
    const at = Number((e.target as HTMLElement).dataset.row ?? -1);

    if (at < 0) return;

    if (e.key === "Enter") {
      e.preventDefault();
      tree.commit(tree.chosen);

      return;
    }

    if (typedLetter(e)) return tree.find();
    const next = steppedIndex(e.key, at, tree);

    if (next === null) return;
    e.preventDefault();
    if (next < 0 || next === at) return;
    tree.select(tree.rows[next].id);
    rowAt(e.currentTarget, next)?.focus();
  };
}

function Disclosure({
  row,
  toggle,
}: {
  row: TargetRow;
  toggle: (id: string) => void;
}) {
  const folder = row.id;

  if (!folder || !row.expandable)
    return <span className="drivemovetoggle" aria-hidden="true" />;

  return (
    <span
      className="drivemovetoggle"
      aria-hidden="true"
      data-open={row.expanded || undefined}
      onClick={(e) => {
        e.stopPropagation();
        toggle(folder);
      }}
      onDoubleClick={(e) => e.stopPropagation()}
    >
      <ChevronRight />
    </span>
  );
}

function RowName({ row, t }: { row: TargetRow; t: T }) {
  return (
    <span className="drivemovename">
      <span>{row.id === null ? t("drive") : row.name}</span>
      {row.place && <small>{row.place}</small>}
    </span>
  );
}

interface RowProps {
  row: TargetRow;
  index: number;
  stop: boolean;
  tree: TreeControl;
  chosenRef: ChosenRef;
}

function TargetItem({ row, index, stop, tree, chosenRef }: RowProps) {
  const chosen = row.id === tree.chosen;
  const Icon = row.id === null ? HardDrive : Folder;

  return (
    <div
      ref={chosen ? chosenRef : undefined}
      role="treeitem"
      className="drivemoverow"
      data-row={index}
      aria-level={row.depth + 1}
      aria-selected={chosen}
      aria-expanded={row.expandable ? row.expanded : undefined}
      aria-disabled={row.moving || undefined}
      tabIndex={stop ? 0 : -1}
      style={{ "--depth": row.depth } as CSSProperties}
      onClick={(e) => {
        if (row.moving) return;
        e.currentTarget.focus();
        tree.open(row.id);
      }}
      onDoubleClick={() => !row.moving && tree.commit(row.id)}
    >
      <Disclosure row={row} toggle={tree.toggle} />
      <Icon aria-hidden="true" />
      <RowName row={row} t={tree.t} />
      {row.id === tree.home && !row.place && (
        <small className="drivemovehere">{tree.t("driveCurrentPlace")}</small>
      )}
    </div>
  );
}

function TargetTree({
  tree,
  box,
  chosenRef,
}: {
  tree: TreeControl;
  box: ChosenRef;
  chosenRef: ChosenRef;
}) {
  const { rows, t } = tree;
  const shown = rows.some((row) => row.id === tree.chosen);
  const stop = shown ? tree.chosen : rows[0]?.id;

  if (!rows.length) return <p className="drivemovenone">{t("noResults")}</p>;

  return (
    <div
      ref={box}
      className="drivemovetree"
      role="tree"
      aria-label={t("driveFolders")}
      onKeyDown={treeKeys(tree)}
    >
      {rows.map((row, index) => (
        <TargetItem
          key={row.id ?? ""}
          row={row}
          index={index}
          stop={row.id === stop}
          tree={tree}
          chosenRef={chosenRef}
        />
      ))}
    </div>
  );
}

function FolderFilter({
  value,
  change,
  field,
  enter,
  t,
}: {
  value: string;
  change: (value: string) => void;
  field: RefObject<HTMLInputElement | null>;
  enter: () => void;
  t: T;
}) {
  return (
    <label className="drivemovefind">
      <Search aria-hidden="true" />
      <input
        ref={field}
        type="search"
        value={value}
        placeholder={t("driveFindFolder")}
        aria-label={t("driveFindFolder")}
        onChange={(e) => change(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "ArrowDown" && e.key !== "Enter") return;
          e.preventDefault();
          enter();
        }}
      />
    </label>
  );
}

function DestinationCrumbs({
  drive,
  tree,
}: {
  drive: Notebook;
  tree: TreeControl;
}) {
  const { chosen, t } = tree;

  return (
    <nav className="drivecrumbs" aria-label={t("driveMoveDestination")}>
      <button
        aria-current={chosen === null ? "page" : undefined}
        onClick={() => tree.open(null)}
      >
        <HardDrive />
        {t("drive")}
      </button>
      {folderTrail(drive, chosen).map((page) => (
        <Fragment key={page.id}>
          <span className="slash">/</span>
          <button
            aria-current={page.id === chosen ? "page" : undefined}
            onClick={() => tree.open(page.id)}
          >
            {driveItem(page)?.name}
          </button>
        </Fragment>
      ))}
    </nav>
  );
}

function Destination({ drive, tree }: { drive: Notebook; tree: TreeControl }) {
  const { t } = tree;

  return (
    <div className="drivemovedestination">
      <span>{t("driveMoveDestination")}</span>
      <DestinationCrumbs drive={drive} tree={tree} />
      {tree.chosen === tree.home && <small>{t("driveCurrentPlace")}</small>}
    </div>
  );
}

function movingWhat(drive: Notebook, ids: string[], t: T) {
  const items = ids.flatMap((id) => {
    const page = drive.pages.get(id);

    return (page && driveItem(page)) || [];
  });

  if (items.length === 1)
    return t("driveQuotedName").replace("{name}", () => items[0].name);

  return t("driveItemCount").replace("{count}", String(items.length));
}

function movingFolders(drive: Notebook, ids: string[]) {
  return new Set(ids.filter((id) => drive.pages.get(id)?.kind === "folder"));
}

function folderMaker(
  props: SheetProps,
  tree: TreeControl,
  show: (id: string) => void,
) {
  const { drive, ask, guard, t } = props;

  return () =>
    guard(async () => {
      const place = folderName(drive, tree.chosen, t("drive"));
      const name = await ask(t("newFolder"), "", {
        detail: t("driveNewFolderIn").replace("{name}", () => place),
      });

      if (!name?.trim()) return;
      const made = createFolder(drive, name, tree.chosen);

      await drive.flush();
      show(made.id);
    });
}

function useMoveTree(props: SheetProps) {
  const { drive, ids, t } = props;
  const targets = useTargets(drive, ids, props.start);
  const [filter, setFilter] = useState("");
  const field = useRef<HTMLInputElement | null>(null);
  const moving = movingFolders(drive, ids);
  const index = folderIndex(drive, props.lang);
  const tree: TreeControl = {
    rows: filter.trim()
      ? matchingRows(index, filter, moving, t("drive"))
      : targetRows(index, targets.expanded, moving),
    chosen: targets.chosen,
    home: homeOf(drive, ids),
    select: targets.select,
    open: targets.open,
    toggle: targets.toggle,
    commit: (target) => fitsInto(drive, ids, target) && props.move(target),
    find: () => field.current?.focus(),
    t,
  };
  const changeFilter = (value: string) => {
    setFilter(value);
    if (!value.trim()) targets.reveal(targets.chosen);
  };
  const showMade = (id: string) => {
    setFilter("");
    targets.open(id);
  };

  return { tree, filter, changeFilter, showMade, field };
}

function useTreeFocus(tree: TreeControl) {
  const box = useRef<HTMLDivElement | null>(null);
  const chosenRef = useRef<HTMLDivElement | null>(null);
  const enter = () => {
    const first = usableFrom(tree.rows, 0, 1);

    if (first < 0) return;
    tree.select(tree.rows[first].id);
    rowAt(box.current, first)?.focus();
  };

  useEffect(() => {
    chosenRef.current?.scrollIntoView({ block: "nearest" });
  }, []);

  return { box, chosenRef, enter };
}

export function MoveSheet(props: SheetProps) {
  const { drive, ids, t, close } = props;
  const { tree, filter, changeFilter, showMade, field } = useMoveTree(props);
  const focus = useTreeFocus(tree);

  return (
    <Panel
      title={t("driveMoveTo")}
      t={t}
      close={close}
      className="drivemove"
      focus={props.mobile ? undefined : focus.chosenRef}
    >
      <p className="drivemovewhat">{movingWhat(drive, ids, t)}</p>
      <FolderFilter
        value={filter}
        change={changeFilter}
        field={field}
        enter={focus.enter}
        t={t}
      />
      <TargetTree tree={tree} box={focus.box} chosenRef={focus.chosenRef} />
      <Destination drive={drive} tree={tree} />
      <footer>
        <button
          className="drivemovenew"
          aria-label={t("newFolder")}
          onClick={folderMaker(props, tree, showMade)}
        >
          <FolderPlus aria-hidden="true" />
          <span>{t("newFolder")}</span>
        </button>
        <button className="drivemovecancel" onClick={close}>
          {t("cancel")}
        </button>
        <button
          className="primary"
          disabled={!fitsInto(drive, ids, tree.chosen)}
          onClick={() => tree.commit(tree.chosen)}
        >
          {t("driveMoveHere")}
        </button>
      </footer>
    </Panel>
  );
}
