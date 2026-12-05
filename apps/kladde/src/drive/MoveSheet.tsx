import { Fragment, useState } from "react";
import { ChevronRight, Folder, FolderPlus, HardDrive } from "lucide-react";
import type { T } from "../locale/locale";
import { mayMove, treeParent, type Notebook } from "../notebook/notebook";
import { Panel, type Ask } from "../ui/dialog";
import {
  childPages,
  createFolder,
  driveItem,
  folderTrail,
  type DriveItem,
} from "./drive";
import type { Guard } from "./guard";

interface SheetProps {
  drive: Notebook;
  ids: string[];
  start: string | null;
  ask: Ask;
  guard: Guard;
  t: T;
  lang: string;
  move: (target: string | null) => void;
  close: () => void;
}

function foldersIn(
  drive: Notebook,
  at: string | null,
  ids: string[],
  lang: string,
) {
  const collator = new Intl.Collator(lang, {
    numeric: true,
    sensitivity: "base",
  });

  return childPages(drive, at)
    .flatMap((page) => driveItem(page) ?? [])
    .filter((item) => item.kind === "folder" && !ids.includes(item.id))
    .sort((a, b) => collator.compare(a.name, b.name));
}

export function fitsInto(
  drive: Notebook,
  ids: string[],
  target: string | null,
) {
  const pages = ids.flatMap((id) => drive.pages.get(id) ?? []);

  return (
    pages.length === ids.length &&
    pages.length > 0 &&
    pages.every((page) => mayMove(drive.pages, page.id, target)) &&
    pages.some((page) => treeParent(drive.pages, page) !== target)
  );
}

function SheetCrumbs({
  drive,
  at,
  go,
  t,
}: {
  drive: Notebook;
  at: string | null;
  go: (folder: string | null) => void;
  t: T;
}) {
  return (
    <nav className="drivecrumbs" aria-label={t("breadcrumb")}>
      <button aria-current={at ? undefined : "page"} onClick={() => go(null)}>
        <HardDrive />
        {t("drive")}
      </button>
      {folderTrail(drive, at).map((page) => (
        <Fragment key={page.id}>
          <span className="slash">/</span>
          <button
            aria-current={page.id === at ? "page" : undefined}
            onClick={() => go(page.id)}
          >
            {driveItem(page)?.name}
          </button>
        </Fragment>
      ))}
    </nav>
  );
}

function FolderChoices({
  folders,
  go,
  t,
}: {
  folders: DriveItem[];
  go: (folder: string) => void;
  t: T;
}) {
  if (!folders.length)
    return <p className="drivenote">{t("driveNoSubfolders")}</p>;

  return (
    <ul className="drivemovelist">
      {folders.map((folder) => (
        <li key={folder.id}>
          <button onClick={() => go(folder.id)}>
            <Folder />
            <span>{folder.name}</span>
            <ChevronRight />
          </button>
        </li>
      ))}
    </ul>
  );
}

export function MoveSheet(props: SheetProps) {
  const { drive, ids, ask, guard, t, close } = props;
  const [at, setAt] = useState(props.start);
  const shown = at && drive.pages.get(at)?.archived ? null : at;
  const newFolder = () =>
    guard(async () => {
      const name = await ask(t("newFolder"), "");

      if (!name?.trim()) return;
      const made = createFolder(drive, name, shown);

      await drive.flush();
      setAt(made.id);
    });

  return (
    <Panel title={t("driveMoveTo")} t={t} close={close} className="drivemove">
      <SheetCrumbs drive={drive} at={shown} go={setAt} t={t} />
      <FolderChoices
        folders={foldersIn(drive, shown, ids, props.lang)}
        go={setAt}
        t={t}
      />
      <footer>
        <button className="drivemovenew" onClick={newFolder}>
          <FolderPlus />
          {t("newFolder")}
        </button>
        <button onClick={close}>{t("cancel")}</button>
        <button
          className="primary"
          disabled={!fitsInto(drive, ids, shown)}
          onClick={() => props.move(shown)}
        >
          {t("driveMoveHere")}
        </button>
      </footer>
    </Panel>
  );
}
