import { useCallback, useEffect, useState } from "react";
import { FolderOpen, Settings } from "lucide-react";
import type { T } from "../locale/locale";
import { ActionRow } from "../ui/ActionRow";
import { Select } from "../ui/Select";
import { SwitchItem } from "../ui/SwitchItem";
import {
  EVICT_DAYS,
  finderStatus,
  openFinderSettings,
  revealInFinder,
  setFinder,
  setFinderEviction,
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

function evictChoices(t: T) {
  return EVICT_DAYS.map((days) => ({
    value: String(days),
    label: days
      ? t("driveFinderEvictDays").replace("{days}", String(days))
      : t("driveFinderEvictNever"),
  }));
}

interface EvictionProps {
  status: FinderStatus;
  change: (days: number) => void;
  t: T;
}

function FinderEviction({ status, change, t }: EvictionProps) {
  if (!status.enabled) return null;

  return (
    <>
      <label>
        {t("driveFinderEvict")}
        <Select
          label={t("driveFinderEvict")}
          value={String(status.evictDays)}
          choices={evictChoices(t)}
          change={(value) => change(Number(value))}
        />
      </label>
      <p className="settinghint">{t("driveFinderEvictHint")}</p>
    </>
  );
}

export function DriveFinderSettings({ t }: { t: T }) {
  const { status, refresh } = useFinderStatus();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);

  if (!status?.available) return null;

  const apply = (change: Promise<void>) => {
    setBusy(true);
    void change
      .then(
        () => setFailed(false),
        () => setFailed(true),
      )
      .then(refresh)
      .finally(() => setBusy(false));
  };
  const toggle = () => {
    if (!busy) apply(setFinder(!status.enabled));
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
      <FinderEviction
        status={status}
        change={(days) => apply(setFinderEviction(days))}
        t={t}
      />
      {failed && <p role="alert">{t("driveSettingFailed")}</p>}
    </>
  );
}
