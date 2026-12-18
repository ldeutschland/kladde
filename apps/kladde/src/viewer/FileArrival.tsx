import type { T, Word } from "../locale/locale";
import type { FileWait } from "../files/attachments";
import { useTransfers } from "../files/useTransfers";

const WAIT_TEXT: Record<FileWait, Word> = {
  upload: "fileWaitsForUpload",
  offline: "fileWaitsForNetwork",
  retry: "previewLoading",
};

function useDownload(doc: string) {
  const { overview } = useTransfers();
  const moving = overview.files.find(
    (file) => file.doc === doc && file.direction === "down",
  );

  return moving && moving.total > 0 ? moving : null;
}

export function FileArrival({
  doc,
  waiting,
  failed,
  t,
}: {
  doc: string;
  waiting: FileWait | null;
  failed: boolean;
  t: T;
}) {
  const download = useDownload(doc);

  if (failed)
    return (
      <p className="viewernote" role="status">
        {t("noFilePreview")}
      </p>
    );

  if (waiting && waiting !== "retry")
    return (
      <p className="viewernote" role="status">
        {t(WAIT_TEXT[waiting])}
      </p>
    );

  if (!download)
    return (
      <p className="viewernote" role="status">
        {t("previewLoading")}
      </p>
    );

  const percent = Math.min(
    100,
    Math.floor((download.done / download.total) * 100),
  );

  return (
    <div className="viewernote viewerarrival" role="status">
      <p>{t("fileDownloading").replace("{percent}", String(percent))}</p>
      <progress max={download.total} value={download.done} />
    </div>
  );
}
