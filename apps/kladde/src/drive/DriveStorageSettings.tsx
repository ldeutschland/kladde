import { useEffect, useState } from "react";
import { Trash2 } from "lucide-react";
import type { T } from "../locale/locale";
import type { Ask } from "../ui/dialog";
import { emptyTrash } from "../workspace/commands";
import { formatBytes } from "./driveFormat";
import {
  driveStorage,
  trashedBytes,
  type DriveStorage,
  type ServerUsage,
} from "./storageUsage";
import { useGuard } from "./guard";
import { useDrive } from "./useDrive";

interface StorageProps {
  ask: Ask;
  t: T;
  lang: string;
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="settingrow">
      <span>{label}</span>
      <span className="drivestoragevalue">{value}</span>
    </div>
  );
}

function usedText(server: ServerUsage, t: T, lang: string) {
  const used = formatBytes(server.used, lang);

  if (server.quota === null)
    return t("driveStorageUsed").replace("{used}", used);

  return t("driveStorageUsedOf")
    .replace("{used}", used)
    .replace("{quota}", formatBytes(server.quota, lang));
}

function ServerPart({
  storage,
  t,
  lang,
}: { storage: DriveStorage } & Omit<StorageProps, "ask">) {
  const { server } = storage;

  if (!storage.signedIn)
    return <p className="settinghint">{t("driveOnlyHere")}</p>;
  if (!server) return <p className="settinghint">{t("driveStorageUnknown")}</p>;

  return (
    <>
      <Fact
        label={t("driveStorageAccount")}
        value={usedText(server, t, lang)}
      />
      {server.quota !== null && (
        <progress
          max={server.quota}
          value={Math.min(server.used, server.quota)}
          aria-label={t("driveStorageAccount")}
        />
      )}
      <Fact label={t("drive")} value={formatBytes(server.drive, lang)} />
    </>
  );
}

function TrashPart({ ask, t, lang }: StorageProps) {
  const { drive } = useDrive();
  const [problem, setProblem] = useState("");
  const guard = useGuard(setProblem);

  if (!drive) return null;
  const trashed = trashedBytes(drive);

  return (
    <>
      <Fact label={t("driveTrashTitle")} value={formatBytes(trashed, lang)} />
      {trashed > 0 && (
        <button
          className="danger"
          onClick={() => guard(() => emptyTrash(drive, ask, t))}
        >
          <Trash2 />
          {t("emptyTrash")}
        </button>
      )}
      {problem && <p role="alert">{problem}</p>}
    </>
  );
}

function useStorage() {
  const [storage, setStorage] = useState<DriveStorage | null | undefined>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;

    driveStorage().then(
      (loaded) => live && setStorage(loaded),
      () => live && setFailed(true),
    );

    return () => {
      live = false;
    };
  }, []);

  return { storage, failed };
}

export function DriveStorageSettings(props: StorageProps) {
  const { t, lang } = props;
  const { storage, failed } = useStorage();

  if (failed) return <p role="alert">{t("driveStorageFailed")}</p>;
  if (storage === undefined)
    return <p className="settinghint">{t("loading")}</p>;
  if (storage === null)
    return <p className="settinghint">{t("driveStorageNone")}</p>;

  return (
    <div className="drivestorage">
      <h3>{t("driveStorageServer")}</h3>
      <ServerPart storage={storage} t={t} lang={lang} />
      <h3>{t("driveStorageHere")}</h3>
      <Fact
        label={t("driveStorageStored")}
        value={formatBytes(storage.stored, lang)}
      />
      {storage.waiting > 0 && (
        <Fact
          label={t("driveStorageWaiting")}
          value={formatBytes(storage.waiting, lang)}
        />
      )}
      <TrashPart {...props} />
      <p className="settinghint">{t("driveStorageHint")}</p>
    </div>
  );
}
