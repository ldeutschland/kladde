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
import { LoadingLine } from "../ui/LoadingLine";
import { SwitchItem } from "../ui/SwitchItem";
import { driveSwitchedOff } from "./drive";
import { switchDrive, switchProblem } from "./driveSwitch";
import { useGuard } from "./guard";
import { DriveBackupSettings } from "./DriveBackupSettings";
import { DriveFinderSettings } from "./DriveFinderSettings";
import { DriveOfflineSettings } from "./DriveOfflineSettings";
import { DriveSearchSettings } from "./DriveSearchSettings";
import { DriveVersionSettings } from "./DriveVersionSettings";
import { useDrive } from "./useDrive";

const ON_THIS_DEVICE = true;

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

function IcloudPart({
  storage,
  t,
  lang,
}: { storage: DriveStorage } & Omit<StorageProps, "ask">) {
  const { server } = storage;

  return (
    <>
      {server ? (
        <Fact label={t("drive")} value={formatBytes(server.drive, lang)} />
      ) : (
        <p className="settinghint">{t("driveIcloudUnknown")}</p>
      )}
      <p className="settinghint">{t("driveIcloudFreeHint")}</p>
    </>
  );
}

function ServerPart({
  storage,
  t,
  lang,
}: { storage: DriveStorage } & Omit<StorageProps, "ask">) {
  const { server } = storage;

  if (!storage.signedIn)
    return <p className="settinghint">{t("driveOnlyHere")}</p>;
  if (storage.icloud) return <IcloudPart storage={storage} t={t} lang={lang} />;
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
  const [asking, setAsking] = useState(true);
  const [off, setOff] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;
    const show = async () => {
      const [switched, local] = await Promise.all([
        driveSwitchedOff(),
        driveStorage(ON_THIS_DEVICE),
      ]);

      if (!live) return;
      setOff(switched);
      setStorage(local);
      if (!local?.signedIn) return;
      const whole = await driveStorage();

      if (live) setStorage(whole);
    };

    show()
      .catch(() => live && setFailed(true))
      .finally(() => live && setAsking(false));

    return () => {
      live = false;
    };
  }, []);

  return { storage, asking, off, failed };
}

function SwitchPart({
  storage,
  ask,
  t,
  lang,
}: StorageProps & { storage: DriveStorage }) {
  const { drive } = useDrive();
  const [problem, setProblem] = useState("");
  const turnOff = async () => {
    const wanted = await ask(t("driveTurnOffQuestion"), undefined, {
      detail: t("driveTurnOffDetail").replace(
        "{size}",
        formatBytes(storage.stored, lang),
      ),
      action: t("driveTurnOff"),
      danger: true,
    });

    if (!wanted) return;
    await drive?.flush();
    await switchDrive(false).catch((error) =>
      setProblem(switchProblem(error, t)),
    );
  };

  return (
    <>
      <SwitchItem label={t("driveOnThisDevice")} pressed toggle={turnOff} />
      {problem && <p role="alert">{problem}</p>}
    </>
  );
}

function OffPart({ t }: { t: T }) {
  const [problem, setProblem] = useState("");

  return (
    <>
      <SwitchItem
        label={t("driveOnThisDevice")}
        pressed={false}
        toggle={() =>
          switchDrive(true).catch((error) =>
            setProblem(switchProblem(error, t)),
          )
        }
      />
      <p className="settinghint">{t("driveOffHint")}</p>
      {problem && <p role="alert">{problem}</p>}
    </>
  );
}

function SearchPart({ ask, t }: StorageProps) {
  const { drive, error } = useDrive();

  if (!drive) return error ? null : <LoadingLine t={t} />;

  return <DriveSearchSettings drive={drive} ask={ask} t={t} />;
}

function VersionPart({ t }: StorageProps) {
  const { drive } = useDrive();

  return drive && <DriveVersionSettings drive={drive} t={t} />;
}

function BackupPart({ ask, t }: StorageProps) {
  const { drive } = useDrive();

  return <DriveBackupSettings drive={drive} ask={ask} t={t} />;
}

export function DriveStorageSettings(props: StorageProps) {
  const { t, lang } = props;
  const { storage, asking, off, failed } = useStorage();

  if (failed) return <p role="alert">{t("driveStorageFailed")}</p>;
  if (off) return <OffPart t={t} />;
  if (storage === undefined) return <LoadingLine t={t} />;
  if (storage === null)
    return (
      <div className="drivestorage">
        <p className="settinghint">{t("driveStorageNone")}</p>
        <DriveBackupSettings drive={null} ask={props.ask} t={t} />
      </div>
    );

  return (
    <div className="drivestorage">
      <SwitchPart {...props} storage={storage} />
      <DriveFinderSettings t={t} />
      <SearchPart {...props} />
      <DriveOfflineSettings {...props} />
      <VersionPart {...props} />
      <h3>
        {t(
          storage.signedIn && storage.icloud
            ? "driveStorageIcloud"
            : "driveStorageServer",
        )}
      </h3>
      {asking ? (
        <LoadingLine t={t} />
      ) : (
        <ServerPart storage={storage} t={t} lang={lang} />
      )}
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
      <BackupPart {...props} />
    </div>
  );
}
