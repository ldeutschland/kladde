import { useState, type DragEvent, type RefObject } from "react";
import { HardDrive } from "lucide-react";
import type { T } from "../locale/locale";
import { treeParent, type Notebook } from "../notebook/notebook";
import { allowDrop, carriesFiles } from "../ui/dragDrop";
import { createFolder, driveItem } from "./drive";
import { useDriveActions, useImport } from "./driveActions";
import { DriveList } from "./DriveList";
import { DrivePreview } from "./DrivePreview";
import { DRIVE_TRASH } from "./driveSteps";
import { DriveToolbar } from "./DriveToolbar";
import { DriveTrash } from "./DriveTrash";
import { useGuard } from "./guard";
import { useDrive } from "./useDrive";

interface DriveProps {
  step: string;
  folder: string | null;
  open: (step: string) => void;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}

function shownFolder(drive: Notebook, folder: string | null) {
  const page = folder ? drive.pages.get(folder) : undefined;

  return page?.kind === "folder" && !page.archived ? page.id : null;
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

function useViewDrop(receive: (transfer: DataTransfer) => void) {
  const [dropping, setDropping] = useState(false);

  return {
    dropping,
    handlers: {
      onDragOver: (e: DragEvent) => {
        if (!carriesFiles(e)) return;
        allowDrop(e, "copy");
        setDropping(true);
      },
      onDragLeave: (e: DragEvent) =>
        e.currentTarget === e.target && setDropping(false),
      onDrop: (e: DragEvent) => {
        setDropping(false);
        if (!carriesFiles(e)) return;
        e.preventDefault();
        receive(e.dataTransfer);
      },
    },
  };
}

function Notes({
  adopted,
  busy,
  problem,
  t,
}: {
  adopted: number;
  busy: string;
  problem: string;
  t: T;
}) {
  return (
    <>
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
    </>
  );
}

function DriveView({
  drive,
  adopted,
  ...props
}: DriveProps & { drive: Notebook; adopted: number }) {
  const { t, lang, step, viewRef } = props;
  const [problem, setProblem] = useState("");
  const guard = useGuard(setProblem);
  const folder = shownFolder(drive, props.folder);
  const items = childrenOf(drive, folder, lang);
  const { actions, ask, asking, shown, setShown } = useDriveActions(
    drive,
    props.open,
    t,
    guard,
  );
  const importing = useImport(drive, t, guard);
  const drop = useViewDrop((transfer) => importing.dropped(transfer, folder));
  const newFolder = () =>
    guard(async () => {
      const name = await ask(t("newFolder"), "");

      if (name?.trim()) createFolder(drive, name, folder);
      await drive.flush();
    });

  return (
    <article
      className="driveview"
      ref={viewRef}
      data-view={step}
      data-drop={drop.dropping || undefined}
      {...drop.handlers}
    >
      <DriveToolbar
        drive={drive}
        folder={folder}
        open={props.open}
        actions={actions}
        receive={importing.dropped}
        picked={importing.picked}
        newFolder={newFolder}
        guard={guard}
        t={t}
      />
      <Notes adopted={adopted} busy={importing.busy} problem={problem} t={t} />
      {items.length ? (
        <DriveList
          key={folder ?? ""}
          items={items}
          actions={actions}
          receive={importing.dropped}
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

function DriveEmpty({ t, root }: { t: T; root: boolean }) {
  return (
    <div className="driveempty">
      <HardDrive />
      <p>{root ? t("driveEmpty") : t("driveFolderEmpty")}</p>
      <small>{t("driveEncrypted")}</small>
    </div>
  );
}
