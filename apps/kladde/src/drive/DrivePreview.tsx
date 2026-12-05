import { useEffect, useState } from "react";
import type { T } from "../locale/locale";
import type { Entry, Notebook } from "../notebook/notebook";
import { fileBlob, localFile, streamedFile } from "../files/attachments";
import { FileViewer } from "../viewer/FileViewer";
import { Panel } from "../ui/dialog";
import type { PreviewKind } from "./previewKinds";
import type { Revision } from "./revisions";
import { useSwipeStep } from "./useSwipeStep";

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
  notify: (text: string) => void;
  close: () => void;
}

function fileUrl(revision: Revision) {
  return "kladde-file:" + revision.id;
}

function useLoaded<V>(load: () => Promise<V>, release?: (value: V) => void) {
  const [value, setValue] = useState<V | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;
    let made: V | null = null;

    load().then(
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

  return { value, failed };
}

function MediaPreview({ drive, shown, t }: PreviewProps) {
  const url = fileUrl(shown.revision);
  const streamed = streamedFile(drive, shown.entry, url);
  const { value, failed } = useLoaded(
    async () => streamed || (await localFile(drive, shown.entry, url)),
    (made) => made.startsWith("blob:") && URL.revokeObjectURL(made),
  );

  if (failed) return <p className="driveproblem">{t("driveNoPreview")}</p>;
  if (!value) return <p className="drivenote">{t("previewLoading")}</p>;
  if (shown.revision.type.startsWith("audio/"))
    return <audio controls autoPlay src={value} />;

  return <video controls autoPlay src={value} />;
}

function TextPreview({ drive, shown, t }: PreviewProps) {
  const { value, failed } = useLoaded(async () =>
    (await fileBlob(drive, shown.entry, shown.revision.id, TEXT_TYPE)).text(),
  );

  if (failed) return <p className="driveproblem">{t("driveNoPreview")}</p>;
  if (value === null) return <p className="drivenote">{t("previewLoading")}</p>;

  return <pre className="drivetext">{value}</pre>;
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
      {shown.kind === "media" ? (
        <MediaPreview {...props} />
      ) : (
        <TextPreview {...props} />
      )}
    </Panel>
  );
}
