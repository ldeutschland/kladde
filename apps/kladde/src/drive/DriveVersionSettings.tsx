import { useState } from "react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { Select } from "../ui/Select";
import {
  DEFAULT_RETENTION,
  RETENTION_DAYS,
  RETENTION_MAX,
  readRetention,
  saveRetention,
  type Retention,
} from "./retention";

function dayChoices(t: T) {
  return RETENTION_DAYS.map((days) => ({
    value: String(days),
    label: days
      ? t("driveKeepDays").replace("{days}", String(days))
      : t("driveKeepNone"),
  }));
}

function maxChoices() {
  return RETENTION_MAX.map((max) => ({
    value: String(max),
    label: String(max),
  }));
}

export function DriveVersionSettings({ drive, t }: { drive: Notebook; t: T }) {
  const [failed, setFailed] = useState(false);
  const shown = readRetention(drive) ?? DEFAULT_RETENTION;
  const change = (next: Partial<Retention>) =>
    saveRetention(drive, { ...shown, ...next }).then(
      () => setFailed(false),
      () => setFailed(true),
    );

  return (
    <>
      <h3>{t("driveVersionsTitle")}</h3>
      <label>
        {t("driveKeepVersions")}
        <Select
          label={t("driveKeepVersions")}
          value={String(shown.days)}
          choices={dayChoices(t)}
          change={(value) => void change({ days: Number(value) })}
        />
      </label>
      {shown.days > 0 && (
        <label>
          {t("driveKeepAtMost")}
          <Select
            label={t("driveKeepAtMost")}
            value={String(shown.max)}
            choices={maxChoices()}
            change={(value) => void change({ max: Number(value) })}
          />
        </label>
      )}
      <p className="settinghint">{t("driveVersionsHint")}</p>
      {failed && <p role="alert">{t("driveSettingFailed")}</p>}
    </>
  );
}
