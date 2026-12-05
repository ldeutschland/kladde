import {
  Fragment,
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
} from "react";
import {
  Cloud,
  CloudOff,
  Download,
  Eye,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Pencil,
  Trash2,
  Upload,
} from "lucide-react";
import type { T } from "../locale/locale";
import { treeParent, type Notebook, type Page } from "../notebook/notebook";
import { exportFile } from "../files/attachments";
import { useAsk } from "../ui/dialog";
import { showContextMenu, type MenuEntry } from "../ui/ContextMenu";
import { allowDrop, carriesFiles, droppedFiles } from "../ui/dragDrop";
import {
  addFile,
  connectDrive,
  createFolder,
  driveItem,
  renameItem,
  type DriveItem,
} from "./drive";
import { DRIVE_ROOT, DRIVE_TRASH, driveStep } from "./driveSteps";
import { DrivePreview, type DriveShown } from "./DrivePreview";
import { previewKind, type PreviewKind } from "./previewKinds";
import { DriveTrash } from "./DriveTrash";
import { formatBytes, formatDate } from "./driveFormat";
import { fileState } from "./revisions";
import { driveSyncState, useDrive } from "./useDrive";
import { useGuard, type Guard } from "./guard";
import { iconOf } from "./driveIcons";

const MAX_DEPTH = 64;

interface DriveProps {
  step: string;
  folder: string | null;
  open: (step: string) => void;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}

interface DriveActions {
  open: (item: DriveItem) => void;
  download: (item: DriveItem) => void;
  rename: (item: DriveItem) => void;
  trash: (item: DriveItem) => void;
}

function shownFolder(drive: Notebook, folder: string | null) {
  const page = folder ? drive.pages.get(folder) : undefined;

  return page?.kind === "folder" && !page.archived ? page.id : null;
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

function childrenOf(drive: Notebook, folder: string | null, lang: string) {
  const collator = new Intl.Collator(lang, {
    numeric: true,
    sensitivity: "base",
  });
  const items = [...drive.pages.values()]
    .filter(
      (page) => !page.archived && treeParent(drive.pages, page) === folder,
    )
    .flatMap((page) => driveItem(page) ?? []);

  return items.sort(
    (a, b) =>
      Number(b.kind === "folder") - Number(a.kind === "folder") ||
      collator.compare(a.name, b.name),
  );
}

export function DriveArea(props: DriveProps) {
  const { drive, adopted, error } = useDrive();

  if (error)
    return (
      <article className="driveview">
        <p className="driveproblem" role="alert">
          {props.t("driveFailed")}
        </p>
      </article>
    );
  if (!drive) return <article className="driveview" aria-busy="true" />;
  if (props.step === DRIVE_TRASH)
    return <DriveTrash {...props} drive={drive} />;

  return <DriveView {...props} drive={drive} adopted={adopted} />;
}

function useDriveActions(drive: Notebook, props: DriveProps, guard: Guard) {
  const [ask, asking] = useAsk(props.t);
  const [shown, setShown] = useState<DriveShown | null>(null);
  const { t } = props;
  const current = async (item: DriveItem) => {
    const entry = await drive.load(item.id);

    return { entry, revision: fileState(entry).current };
  };
  const download = async (item: DriveItem) => {
    const { entry, revision } = await current(item);

    if (revision) await exportFile(drive, entry, revision.id, item.name);
  };
  const preview = async (item: DriveItem, kind: PreviewKind) => {
    const { entry, revision } = await current(item);

    if (revision) setShown({ entry, revision, name: item.name, kind });
  };
  const openFile = (item: DriveItem) => {
    const kind = previewKind(item);

    return kind ? preview(item, kind) : download(item);
  };
  const actions: DriveActions = {
    open: (item) =>
      item.kind === "folder"
        ? props.open(driveStep(item.id))
        : guard(() => openFile(item)),
    download: (item) => guard(() => download(item)),
    rename: (item) =>
      guard(async () => {
        const name = await ask(t("rename"), item.name);

        if (name?.trim()) await renameItem(drive, item.id, name);
      }),
    trash: (item) => guard(() => drive.trashBranch(item.id, Date.now())),
  };

  return { actions, ask, asking, shown, setShown };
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
      run: () => actions.trash(item),
    },
  ];
}

function useUpload(drive: Notebook, folder: string | null, t: T, guard: Guard) {
  const [busy, setBusy] = useState("");
  const upload = (files: File[]) =>
    guard(async () => {
      try {
        for (const [index, file] of files.entries()) {
          setBusy(
            t("driveAdding").replace("{count}", String(files.length - index)),
          );
          await addFile(drive, file, folder);
        }
      } finally {
        setBusy("");
      }
    });

  return { busy, upload };
}

function DriveView({
  drive,
  adopted,
  ...props
}: DriveProps & { drive: Notebook; adopted: number }) {
  const { t, lang, step, viewRef } = props;
  const [problem, setProblem] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [dropping, setDropping] = useState(false);
  const guard = useGuard(setProblem);
  const folder = shownFolder(drive, props.folder);
  const items = childrenOf(drive, folder, lang);
  const { actions, ask, asking, shown, setShown } = useDriveActions(
    drive,
    props,
    guard,
  );
  const { busy, upload } = useUpload(drive, folder, t, guard);
  const newFolder = () =>
    guard(async () => {
      const name = await ask(t("newFolder"), "");

      if (name?.trim()) createFolder(drive, name, folder);
      await drive.flush();
    });
  const drop = (e: DragEvent) => {
    setDropping(false);
    if (!carriesFiles(e)) return;
    e.preventDefault();
    upload(droppedFiles(e));
  };
  const over = (e: DragEvent) => {
    if (!carriesFiles(e)) return;
    allowDrop(e, "copy");
    setDropping(true);
  };

  return (
    <article
      className="driveview"
      ref={viewRef}
      data-view={step}
      data-drop={dropping || undefined}
      onDragOver={over}
      onDragLeave={(e) => e.currentTarget === e.target && setDropping(false)}
      onDrop={drop}
    >
      <DriveToolbar
        drive={drive}
        folder={folder}
        props={props}
        newFolder={newFolder}
        upload={upload}
        guard={guard}
      />
      {adopted > 0 && (
        <p className="drivenote">
          {t("driveAdopted").replace("{count}", String(adopted))}
        </p>
      )}
      {busy && (
        <p className="drivenote" role="status">
          {busy}
        </p>
      )}
      {problem && (
        <p className="driveproblem" role="alert">
          {problem}
        </p>
      )}
      {items.length ? (
        <DriveList
          items={items}
          selected={selected}
          select={setSelected}
          actions={actions}
          t={t}
          lang={lang}
        />
      ) : (
        <DriveEmpty t={t} root={!folder} />
      )}
      {shown && (
        <DrivePreview
          drive={drive}
          shown={shown}
          t={t}
          notify={setProblem}
          close={() => setShown(null)}
        />
      )}
      {asking}
    </article>
  );
}

function DriveToolbar({
  drive,
  folder,
  props,
  newFolder,
  upload,
  guard,
}: {
  drive: Notebook;
  folder: string | null;
  props: DriveProps;
  newFolder: () => void;
  upload: (files: File[]) => void;
  guard: Guard;
}) {
  const { t } = props;

  return (
    <div className="drivebar">
      <DriveCrumbs drive={drive} folder={folder} open={props.open} t={t} />
      <SyncState drive={drive} t={t} guard={guard} />
      <button
        aria-label={t("driveTrashTitle")}
        title={t("driveTrashTitle")}
        onClick={() => props.open(DRIVE_TRASH)}
      >
        <Trash2 />
      </button>
      <button onClick={newFolder}>
        <FolderPlus />
        {t("newFolder")}
      </button>
      <UploadButton t={t} pick={upload} />
    </div>
  );
}

function DriveCrumbs({
  drive,
  folder,
  open,
  t,
}: {
  drive: Notebook;
  folder: string | null;
  open: (step: string) => void;
  t: T;
}) {
  return (
    <nav className="drivecrumbs" aria-label={t("breadcrumb")}>
      <button
        aria-current={folder ? undefined : "page"}
        onClick={() => open(DRIVE_ROOT)}
      >
        <HardDrive />
        {t("drive")}
      </button>
      {trailOf(drive, folder).map((page) => (
        <Fragment key={page.id}>
          <span className="slash">/</span>
          <button
            aria-current={page.id === folder ? "page" : undefined}
            onClick={() => open(driveStep(page.id))}
          >
            {driveItem(page)?.name}
          </button>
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

function UploadButton({ t, pick }: { t: T; pick: (files: File[]) => void }) {
  const input = useRef<HTMLInputElement>(null);

  return (
    <>
      <button className="driveupload" onClick={() => input.current?.click()}>
        <Upload />
        {t("upload")}
      </button>
      <input
        ref={input}
        type="file"
        multiple
        className="hidden"
        tabIndex={-1}
        aria-hidden="true"
        onChange={(e) => {
          pick(Array.from(e.currentTarget.files ?? []));
          e.currentTarget.value = "";
        }}
      />
    </>
  );
}

function DriveList({
  items,
  selected,
  select,
  actions,
  t,
  lang,
}: {
  items: DriveItem[];
  selected: string | null;
  select: (id: string) => void;
  actions: DriveActions;
  t: T;
  lang: string;
}) {
  return (
    <div className="drivelist" role="listbox" aria-label={t("drive")}>
      <div className="drivehead" aria-hidden="true">
        <span>{t("name")}</span>
        <span>{t("driveModified")}</span>
        <span>{t("driveSize")}</span>
      </div>
      {items.map((item) => (
        <DriveRow
          key={item.id}
          item={item}
          chosen={item.id === selected}
          select={() => select(item.id)}
          actions={actions}
          t={t}
          lang={lang}
        />
      ))}
    </div>
  );
}

function DriveRow({
  item,
  chosen,
  select,
  actions,
  t,
  lang,
}: {
  item: DriveItem;
  chosen: boolean;
  select: () => void;
  actions: DriveActions;
  t: T;
  lang: string;
}) {
  const Icon = iconOf(item);
  const menu = (e: MouseEvent<HTMLElement>) => {
    select();
    showContextMenu(e, itemMenu(item, actions, t));
  };
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Enter" || (e.key === " " && item.kind === "file")) {
      e.preventDefault();
      actions.open(item);
    }

    if (e.key === "Backspace" && e.metaKey) actions.trash(item);
  };

  return (
    <button
      className="driverow"
      role="option"
      aria-selected={chosen}
      onClick={select}
      onDoubleClick={() => actions.open(item)}
      onKeyDown={keys}
      onContextMenu={menu}
    >
      <span className="drivename">
        <Icon />
        <span>{item.name}</span>
      </span>
      <span className="drivemeta">{formatDate(item.modified, lang)}</span>
      <span className="drivemeta">
        {item.kind === "file" ? formatBytes(item.size, lang) : "—"}
      </span>
    </button>
  );
}

function DriveEmpty({ t, root }: { t: T; root: boolean }) {
  return (
    <div className="driveempty">
      <HardDrive />
      <p>{root ? t("driveEmpty") : t("driveFolderEmpty")}</p>
      <small>{t("driveEncrypted")}</small>
    </div>
  );
}
