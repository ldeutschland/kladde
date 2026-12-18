import type { RefObject } from "react";
import { RefreshCw } from "lucide-react";
import type { T } from "../locale/locale";
import type { BulkSync } from "./useBulkSync";

function progressText(sync: BulkSync, t: T, lang: string) {
  if (sync.share === null) return t("driveSyncingFinishing");
  const number = new Intl.NumberFormat(lang);

  return t("driveSyncingProgress")
    .replace("{done}", number.format(sync.pulled))
    .replace("{total}", number.format(sync.pulling));
}

export function DriveSyncing({
  sync,
  step,
  t,
  lang,
  viewRef,
}: {
  sync: BulkSync;
  step: string;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}) {
  const title = t("driveSyncingTitle");
  const text = progressText(sync, t, lang);

  return (
    <article
      className="driveview drivesyncing"
      ref={viewRef}
      data-view={step}
      tabIndex={-1}
      aria-busy="true"
    >
      <div className="drivesyncingbox">
        <RefreshCw className="spin" aria-hidden="true" />
        <h2 role="status">{title}</h2>
        <progress
          max={1}
          value={sync.share ?? undefined}
          aria-label={title}
          aria-valuetext={text}
        />
        <p>{text}</p>
        <small>{t("driveSyncingHint")}</small>
      </div>
    </article>
  );
}
