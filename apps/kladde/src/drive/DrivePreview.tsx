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
import { Panel } from "../ui/dialog";
import type { PreviewKind } from "./previewKinds";
import type { Revision } from "./revisions";
import { useSwipeStep } from "./useSwipeStep";
import { ConflictBanner } from "./ConflictBanner";
import { useFileState } from "./useFileState";

const TEXT_TYPE = "text/plain";

export interface DriveShown {
  entry: Entry;
  revision: Revision;
  name: string;
  kind: PreviewKind;
}

interface PreviewProps {
  drive: Notebook;
  shown: DriveShown;
  mobile?: boolean;
  step?: ((direction: 1 | -1) => void) | null;
  t: T;
  lang?: string;
  notify: (text: string) => void;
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

export function DrivePreview(props: PreviewProps) {
  const { drive, shown, t, close } = props;

  useSwipeStep(props.step ?? null);

  if (shown.kind === "image" || shown.kind === "pdf")
    return (
      <FileViewer
        book={drive}
        entry={shown.entry}
        target={{
          block: "",
          url: fileUrl(shown.revision),
          name: shown.name,
          kind: shown.kind,
          readOnly: true,
        }}
        t={t}
        mobile={!!props.mobile}
        notify={props.notify}
        place={() => false}
        close={close}
      />
    );

  return (
    <Panel title={shown.name} t={t} close={close} className="drivepreview">
      <div className="drivepreviewbody" onKeyDown={stepKeys(props.step)}>
        <PreviewConflict {...props} />
        {shown.kind === "media" ? (
          <MediaPreview {...props} />
        ) : (
          <TextPreview {...props} />
        )}
        <PreviewSteps {...props} />
      </div>
    </Panel>
  );
}
