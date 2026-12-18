import { useState } from "react";
import { ChevronRight, Folder, FolderOpen, HardDrive } from "lucide-react";
import type { T } from "../locale/locale";
import { treeParent, type Notebook } from "../notebook/notebook";
import { driveItem, folderTrail, type DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { DRIVE_ROOT, driveStep } from "./driveSteps";
import { useDropTarget, type Dropping } from "./DriveList";

type FolderIndex = Map<string | null, DriveItem[]>;

interface TreeProps {
  drive: Notebook;
  folder: string | null;
  open: (step: string) => void;
  actions: DriveActions;
  receive: Dropping["dropped"];
  t: T;
  lang: string;
}

interface NodeProps {
  index: FolderIndex;
  expanded: ReadonlySet<string>;
  toggle: (id: string) => void;
  props: TreeProps;
}

function folderIndex(drive: Notebook, lang: string): FolderIndex {
  const index: FolderIndex = new Map();
  const collator = new Intl.Collator(lang, { numeric: true });

  for (const page of drive.pages.values()) {
    const item = page.kind === "folder" && !page.archived && driveItem(page);

    if (!item) continue;
    const parent = treeParent(drive.pages, page);
    const siblings = index.get(parent);

    if (siblings) siblings.push(item);
    else index.set(parent, [item]);
  }

  index.forEach((folders) =>
    folders.sort((a, b) => collator.compare(a.name, b.name)),
  );

  return index;
}

function useExpanded(drive: Notebook, folder: string | null) {
  const trail = () => folderTrail(drive, folder).map((page) => page.id);
  const [expanded, setExpanded] = useState(() => new Set(trail()));
  const [shownFor, setShownFor] = useState(folder);

  if (shownFor !== folder) {
    setShownFor(folder);
    setExpanded((now) => new Set([...now, ...trail()]));
  }

  const toggle = (id: string) =>
    setExpanded((now) => {
      const next = new Set(now);

      if (!next.delete(id)) next.add(id);

      return next;
    });

  return { expanded, toggle };
}

function Toggle({
  id,
  open,
  name,
  node,
}: {
  id: string;
  open: boolean;
  name: string;
  node: NodeProps;
}) {
  const { t } = node.props;

  return (
    <button
      className="drivetreetoggle"
      aria-expanded={open}
      aria-label={
        t(open ? "driveCollapseFolder" : "driveExpandFolder") + ": " + name
      }
      onClick={() => node.toggle(id)}
    >
      <ChevronRight aria-hidden="true" />
    </button>
  );
}

function TreeFolder({ item, node }: { item: DriveItem; node: NodeProps }) {
  const { props } = node;
  const drop = useDropTarget(item.id, props.actions, props.receive);
  const children = node.index.get(item.id) ?? [];
  const open = node.expanded.has(item.id);
  const current = props.folder === item.id;
  const Icon = open && children.length ? FolderOpen : Folder;

  return (
    <li>
      <div
        className="drivetreerow"
        data-current={current || undefined}
        data-drop={drop.over || undefined}
        {...drop.handlers}
      >
        {children.length > 0 ? (
          <Toggle id={item.id} open={open} name={item.name} node={node} />
        ) : (
          <span className="drivetreetoggle" aria-hidden="true" />
        )}
        <button
          className="drivetreename"
          aria-current={current ? "page" : undefined}
          onClick={() => props.open(driveStep(item.id))}
        >
          <Icon aria-hidden="true" />
          <span>{item.name}</span>
        </button>
      </div>
      {open && children.length > 0 && (
        <TreeFolders parent={item.id} node={node} />
      )}
    </li>
  );
}

function TreeFolders({
  parent,
  node,
}: {
  parent: string | null;
  node: NodeProps;
}) {
  return (
    <ul>
      {(node.index.get(parent) ?? []).map((item) => (
        <TreeFolder key={item.id} item={item} node={node} />
      ))}
    </ul>
  );
}

function TreeRoot({ node }: { node: NodeProps }) {
  const { props } = node;
  const drop = useDropTarget(null, props.actions, props.receive);
  const current = props.folder === null;

  return (
    <div
      className="drivetreerow drivetreeroot"
      data-current={current || undefined}
      data-drop={drop.over || undefined}
      {...drop.handlers}
    >
      <button
        className="drivetreename"
        aria-current={current ? "page" : undefined}
        onClick={() => props.open(DRIVE_ROOT)}
      >
        <HardDrive aria-hidden="true" />
        <span>{props.t("drive")}</span>
      </button>
    </div>
  );
}

export function DriveTree(props: TreeProps) {
  const { drive, folder, lang, t } = props;
  const index = folderIndex(drive, lang);
  const { expanded, toggle } = useExpanded(drive, folder);
  const node = { index, expanded, toggle, props };

  return (
    <nav className="drivetree" aria-label={t("driveFolderTree")}>
      <TreeRoot node={node} />
      <TreeFolders parent={null} node={node} />
    </nav>
  );
}
