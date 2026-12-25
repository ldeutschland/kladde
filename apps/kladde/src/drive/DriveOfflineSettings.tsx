import { useEffect, useState } from "react";
import { Eraser } from "lucide-react";
import type { T } from "../locale/locale";
import { command } from "../platform/native";
import type { Ask } from "../ui/dialog";
import { LoadingLine } from "../ui/LoadingLine";
import { Select } from "../ui/Select";
import { SwitchItem } from "../ui/SwitchItem";
import { formatBytes } from "./driveFormat";
import {
  CACHE_CHOICES,
  clearDriveCache,
  offlineSettings,
  offlineUsage,
  saveOfflineSettings,
  type OfflineMode,
  type OfflineSettings,
  type OfflineUsage,
} from "./offlineSettings";
import { announcePins } from "./usePins";

interface OfflineProps {
  ask: Ask;
  t: T;
  lang: string;
}

interface Loaded {
  settings: OfflineSettings;
  usage: OfflineUsage | null;
  phone: boolean;
}

const AUTOMATIC = "auto";
const UNLIMITED = "0";
const MODES: [OfflineMode, "all" | "driveKeepMarked"][] = [
  ["all", "all"],
  ["marked", "driveKeepMarked"],
];

async function load(): Promise<Loaded> {
  const [settings, usage, platform] = await Promise.all([
    offlineSettings(),
    offlineUsage(),
    command<string>("platform"),
  ]);

  return { settings, usage, phone: platform === "ios" };
}

function cacheValue({ settings, phone }: Loaded) {
  if (settings.cache === null) return phone ? AUTOMATIC : UNLIMITED;

  return String(settings.cache);
}

function cacheChoices({ usage, phone }: Loaded, t: T, lang: string) {
  const automatic = usage?.budget ?? 0;
  const auto = phone
    ? [
        {
          value: AUTOMATIC,
          label: t("driveCacheAuto").replace(
            "{size}",
            formatBytes(automatic, lang),
          ),
        },
      ]
    : [];

  return [
    ...auto,
    ...CACHE_CHOICES.map((size) => ({
      value: String(size),
      label: formatBytes(size, lang),
    })),
    { value: UNLIMITED, label: t("driveCacheUnlimited") },
  ];
}

function cacheOf(value: string) {
  return value === AUTOMATIC ? null : Number(value);
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="settingrow">
      <span>{label}</span>
      <span className="drivestoragevalue">{value}</span>
    </div>
  );
}

function ModeChoice({
  mode,
  change,
  t,
}: {
  mode: OfflineMode;
  change: (mode: OfflineMode) => void;
  t: T;
}) {
  return (
    <div className="settingrow">
      <span>{t("driveKeepFiles")}</span>
      <div
        className="segmented"
        role="radiogroup"
        aria-label={t("driveKeepFiles")}
      >
        {MODES.map(([key, word]) => (
          <button
            key={key}
            role="radio"
            aria-checked={mode === key}
            onClick={() => change(key)}
          >
            {t(word)}
          </button>
        ))}
      </div>
    </div>
  );
}

function NetworkChoices({
  settings,
  change,
  t,
}: {
  settings: OfflineSettings;
  change: (next: Partial<OfflineSettings>) => void;
  t: T;
}) {
  return (
    <>
      <SwitchItem
        label={t("driveCellular")}
        pressed={settings.cellular}
        toggle={() => change({ cellular: !settings.cellular })}
      />
      <SwitchItem
        label={t("driveLowData")}
        pressed={settings.lowData}
        toggle={() => change({ lowData: !settings.lowData })}
      />
      <p className="settinghint">{t("driveLowDataHint")}</p>
    </>
  );
}

function useOffline() {
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [failed, setFailed] = useState(false);
  const reload = () =>
    load().then(
      (next) => {
        setLoaded(next);
        setFailed(false);
      },
      () => setFailed(true),
    );

  useEffect(() => {
    void reload();
  }, []);

  return { loaded, failed, setFailed, reload };
}

export function DriveOfflineSettings({ ask, t, lang }: OfflineProps) {
  const { loaded, failed, setFailed, reload } = useOffline();

  if (!loaded)
    return (
      <>
        <h3>{t("driveOfflineTitle")}</h3>
        {failed ? (
          <p role="alert">{t("driveSettingFailed")}</p>
        ) : (
          <LoadingLine t={t} />
        )}
      </>
    );
  const { settings, usage, phone } = loaded;
  const change = (next: Partial<OfflineSettings>) =>
    saveOfflineSettings({ ...settings, ...next }).then(
      async () => {
        announcePins();
        await reload();
      },
      () => setFailed(true),
    );
  const clear = async () => {
    const wanted = await ask(t("driveClearCacheQuestion"), undefined, {
      detail: t("driveClearCacheDetail").replace(
        "{size}",
        formatBytes(usage?.cached ?? 0, lang),
      ),
      action: t("driveClearCache"),
    });

    if (!wanted) return;
    await clearDriveCache().then(
      async () => {
        announcePins();
        await reload();
      },
      () => setFailed(true),
    );
  };

  return (
    <>
      <h3>{t("driveOfflineTitle")}</h3>
      <ModeChoice
        mode={settings.mode}
        change={(mode) => void change({ mode })}
        t={t}
      />
      <label>
        {t("driveCache")}
        <Select
          label={t("driveCache")}
          value={cacheValue(loaded)}
          choices={cacheChoices(loaded, t, lang)}
          change={(value) => void change({ cache: cacheOf(value) })}
        />
      </label>
      <p className="settinghint">{t("driveCacheHint")}</p>
      {phone && (
        <NetworkChoices
          settings={settings}
          change={(next) => void change(next)}
          t={t}
        />
      )}
      {usage && (
        <>
          <Fact
            label={t("driveOffline")}
            value={formatBytes(usage.offline, lang)}
          />
          <Fact
            label={t("driveCache")}
            value={formatBytes(usage.cached, lang)}
          />
        </>
      )}
      {usage && usage.cached > 0 && (
        <button className="drivestorageaction" onClick={() => void clear()}>
          <Eraser />
          {t("driveClearCache")}
        </button>
      )}
      {failed && <p role="alert">{t("driveSettingFailed")}</p>}
    </>
  );
}
