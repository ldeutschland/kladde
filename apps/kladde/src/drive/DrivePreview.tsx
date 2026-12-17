import { useEffect, useState, type KeyboardEvent } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import type { T } from "../locale/locale";
import type { Entry, Notebook } from "../notebook/notebook";
import {
  fileBlob,
  localFile,
  streamedFile,
  type FileWait,
  type Waited,
} from "../files/attachments";
import { FileArrival } from "../viewer/FileArrival";
import { FileViewer } from "../viewer/FileViewer";
import type { EditedFile, ViewKind } from "../viewer/viewing";
import { Panel } from "../ui/dialog";
import { editedVersion } from "./drive";
import type { PreviewKind } from "./previewKinds";
import { fileState, type Revision } from "./revisions";
import { useSwipeStep } from "./useSwipeStep";
import { readableVersionError } from "./useVersionUpload";
import { ConflictBanner } from "./ConflictBanner";
import { useFileState } from "./useFileState";

const TEXT_TYPE = "text/plain";

export interface DriveShown {
  entry: Entry;
  revision: Revision;
  name: string;
  kind: PreviewKind;
  page?: number;
}

interface PreviewProps {
  drive: Notebook;
  shown: DriveShown;
  mobile?: boolean;
  step?: ((direction: 1 | -1) => void) | null;
  t: T;
  lang?: string;
  notify: (text: string) => void;
  show: (shown: DriveShown) => void;
  close: () => void;
}

function fileUrl(revision: Revision) {
  return "kladde-file:" + revision.id;
}

function useLoaded<V>(
  load: (waited: Waited) => Promise<V>,
  release?: (value: V) => void,
) {
  const [value, setValue] = useState<V | null>(null);
  const [failed, setFailed] = useState(false);
  const [waiting, setWaiting] = useState<FileWait | null>(null);

  useEffect(() => {
    let live = true;
    let made: V | null = null;

    load((wait) => live && setWaiting(wait)).then(
      (loaded) => {
        made = loaded;
        if (live) setValue(loaded);
      },
      () => live && setFailed(true),
    );

    return () => {
      live = false;
      if (made !== null) release?.(made);
    };
  }, []);

  return { value, failed, waiting };
}

function MediaPreview({ drive, shown, t }: PreviewProps) {
  const url = fileUrl(shown.revision);
  const streamed = streamedFile(drive, shown.entry, url);
  const { value, failed, waiting } = useLoaded(
    async (waited) =>
      streamed || (await localFile(drive, shown.entry, url, waited)),
    (made) => made.startsWith("blob:") && URL.revokeObjectURL(made),
  );

  if (failed) return <p className="driveproblem">{t("driveNoPreview")}</p>;
  if (!value)
    return (
      <FileArrival
        doc={shown.entry.id}
        waiting={waiting}
        failed={false}
        t={t}
      />
    );
  if (shown.revision.type.startsWith("audio/"))
    return <audio controls autoPlay src={value} />;

  return <video controls autoPlay src={value} />;
}

function TextPreview({ drive, shown, t }: PreviewProps) {
  const { value, failed, waiting } = useLoaded(async (waited) => {
    const id = shown.revision.id;

    return (await fileBlob(drive, shown.entry, id, TEXT_TYPE, waited)).text();
  });

  if (failed) return <p className="driveproblem">{t("driveNoPreview")}</p>;
  if (value === null)
    return (
      <FileArrival
        doc={shown.entry.id}
        waiting={waiting}
        failed={false}
        t={t}
      />
    );

  return <pre className="drivetext">{value}</pre>;
}

function PreviewConflict({ drive, shown, t, lang }: PreviewProps) {
  const loaded = useFileState(drive, shown.entry.id);

  if (!loaded || !lang) return null;

  return (
    <ConflictBanner
      drive={drive}
      id={shown.entry.id}
      state={loaded.state}
      t={t}
      lang={lang}
    />
  );
}

function PreviewSteps({ step, t }: PreviewProps) {
  if (!step) return null;

  return (
    <div className="drivepreviewsteps">
      <button aria-label={t("drivePreviousFile")} onClick={() => step(-1)}>
        <ChevronLeft />
      </button>
      <button aria-label={t("driveNextFile")} onClick={() => step(1)}>
        <ChevronRight />
      </button>
    </div>
  );
}

function stepKeys(step: PreviewProps["step"]) {
  return (e: KeyboardEvent<HTMLElement>) => {
    const direction =
      e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;

    if (!step || !direction || e.metaKey || e.altKey) return;
    e.preventDefault();
    step(direction);
  };
}

function isCurrent({ entry, revision }: DriveShown) {
  return fileState(entry).current?.id === revision.id;
}

function placeRevision(props: PreviewProps, url: string, page?: number) {
  const { shown, show } = props;
  const revision = fileState(shown.entry).revisions.find(
    (listed) => fileUrl(listed) === url,
  );

  if (!revision) return false;
  show({ ...shown, revision, page });

  return true;
}

async function savedVersion(props: PreviewProps, file: EditedFile) {
  const { drive, shown, t } = props;
  const saving = editedVersion(drive, shown.entry.id, shown.revision, file);
  const revision = await saving.catch((error: unknown) => {
    throw readableVersionError(error, t);
  });

  return fileUrl(revision);
}

interface ViewedProps extends PreviewProps {
  kind: ViewKind;
  editingChanged: (editing: boolean) => void;
}

function ViewedFile(props: ViewedProps) {
  const { drive, shown, kind } = props;
  const editable = kind === "pdf" && isCurrent(shown);

  return (
    <FileViewer
      book={drive}
      entry={shown.entry}
      target={{
        block: "",
        url: fileUrl(shown.revision),
        name: shown.name,
        kind,
        page: shown.page,
        readOnly: !editable,
      }}
      t={props.t}
      mobile={!!props.mobile}
      notify={props.notify}
      place={(url, _name, _copy, page) => placeRevision(props, url, page)}
      newVersion={editable ? (file) => savedVersion(props, file) : undefined}
      editingChanged={props.editingChanged}
      close={props.close}
    />
  );
}

export function DrivePreview(props: PreviewProps) {
  const { shown, t, close } = props;
  const [editing, setEditing] = useState(false);

  useSwipeStep(editing ? null : (props.step ?? null));

  if (shown.kind === "image" || shown.kind === "pdf")
    return (
      <ViewedFile {...props} kind={shown.kind} editingChanged={setEditing} />
    );

  return (
    <Panel title={shown.name} t={t} close={close} className="drivepreview">
      <div className="drivepreviewbody" onKeyDown={stepKeys(props.step)}>
        <PreviewConflict {...props} />
        {shown.kind === "media" ? (
          <MediaPreview key={shown.revision.id} {...props} />
        ) : (
          <TextPreview key={shown.revision.id} {...props} />
        )}
        <PreviewSteps {...props} />
      </div>
    </Panel>
  );
}
