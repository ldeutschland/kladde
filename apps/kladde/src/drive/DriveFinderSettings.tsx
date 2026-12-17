import { useCallback, useEffect, useState } from "react";
import { FolderOpen, Settings } from "lucide-react";
import type { T } from "../locale/locale";
import { ActionRow } from "../ui/ActionRow";
import { SwitchItem } from "../ui/SwitchItem";
import {
  finderStatus,
  openFinderSettings,
  revealInFinder,
  setFinder,
  type FinderStatus,
} from "./finderStatus";

function useFinderStatus() {
  const [status, setStatus] = useState<FinderStatus | null>(null);
  const refresh = useCallback(
    () =>
      finderStatus().then(
        (found) => setStatus(found),
        () => setStatus(null),
      ),
    [],
  );

  useEffect(() => {
    const check = () => void refresh();

    check();
    window.addEventListener("focus", check);

    return () => window.removeEventListener("focus", check);
  }, [refresh]);

  return { status, refresh };
}

function FinderAccess({ status, t }: { status: FinderStatus; t: T }) {
  if (!status.enabled) return null;

  if (!status.allowed)
    return (
      <>
        <p className="settinghint" role="status">
          {t("driveFinderAllow")}
        </p>
        <ActionRow
          icon={Settings}
          label={t("driveFinderOpenSettings")}
          run={() => void openFinderSettings().catch(() => undefined)}
        />
      </>
    );

  return (
    <ActionRow
      icon={FolderOpen}
      label={t("driveFinderShow")}
      run={() => void revealInFinder().catch(() => undefined)}
    />
  );
}

export function DriveFinderSettings({ t }: { t: T }) {
  const { status, refresh } = useFinderStatus();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);

  if (!status?.available) return null;

  const toggle = () => {
    if (busy) return;
    setBusy(true);
    void setFinder(!status.enabled)
      .then(
        () => setFailed(false),
        () => setFailed(true),
      )
      .then(refresh)
      .finally(() => setBusy(false));
  };

  return (
    <>
      <h3>{t("driveFinderTitle")}</h3>
      <SwitchItem
        label={t("driveFinder")}
        pressed={status.enabled}
        toggle={toggle}
      />
      <p className="settinghint">{t("driveFinderHint")}</p>
      <FinderAccess status={status} t={t} />
      {failed && <p role="alert">{t("driveSettingFailed")}</p>}
    </>
  );
}
