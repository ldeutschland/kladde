import { Download, Eye, FileUp, RotateCcw, Trash2 } from "lucide-react";
import type { T } from "../locale/locale";
import type { Entry, Notebook } from "../notebook/notebook";
import { Panel, type Ask } from "../ui/dialog";
import type { DriveItem } from "./drive";
import { formatBytes, formatDate } from "./driveFormat";
import type { Guard } from "./guard";
import { ConflictBanner } from "./ConflictBanner";
import { readRetention, type Retention } from "./retention";
import type { Revision } from "./revisions";
import { useFileState } from "./useFileState";
import { readableVersionError } from "./useVersionUpload";
import { deleteVersions, restoreVersion } from "./versionActions";
import { deviceName, versionRows, type VersionRow } from "./versionList";

export interface VersionsProps {
  drive: Notebook;
  item: DriveItem;
  t: T;
  lang: string;
  ask: Ask;
  guard: Guard;
  open: (entry: Entry, revision: Revision) => void;
  save: (entry: Entry, revision: Revision) => void;
  newVersion: (item: DriveItem) => void;
  close: () => void;
}

interface RowProps extends VersionsProps {
  row: VersionRow;
  entry: Entry;
}

function keptText(retention: Retention | null, t: T) {
  if (!retention) return t("driveVersionsKeptInvalid");
  if (retention.days === 0) return t("driveVersionsKeptOff");

  return t("driveVersionsKept")
    .replace("{days}", String(retention.days))
    .replace("{max}", String(retention.max));
}

function rowTitle(row: VersionRow, lang: string) {
  const { at, by } = row.revision;

  return [formatDate(at, lang), deviceName(by)].filter(Boolean).join(" · ");
}

function rowDetail(row: VersionRow, lang: string) {
  const { size, by } = row.revision;

  return [formatBytes(size, lang), deviceName(by)].filter(Boolean).join(" · ");
}

function Marks({ row, t }: { row: VersionRow; t: T }) {
  if (row.current)
    return <span className="driveversionmark">{t("driveVersionCurrent")}</span>;
  if (row.head)
    return (
      <span className="driveversionmark conflict">
        {t("driveConflictMark")}
      </span>
    );

  return null;
}

function IconAction({
  label,
  icon: Icon,
  run,
  danger,
}: {
  label: string;
  icon: typeof Eye;
  run: () => void;
  danger?: boolean;
}) {
  return (
    <button
      className={danger ? "danger" : undefined}
      aria-label={label}
      title={label}
      onClick={run}
    >
      <Icon />
    </button>
  );
}

async function askToDelete(props: RowProps) {
  const { ask, t, drive, item, row } = props;
  const agreed = await ask(t("driveDeleteVersionsQuestion"), undefined, {
    detail: t("driveDeleteVersionsDetail"),
    action: t("delete"),
    danger: true,
  });

  if (agreed) await deleteVersions(drive, item.id, row.revision.id);
}

function VersionLine(props: RowProps) {
  const { row, entry, t, lang, guard } = props;
  const title = rowTitle(row, lang);
  const named = (word: Parameters<T>[0]) => `${t(word)}: ${title}`;

  return (
    <li className="driveversion" data-current={row.current || undefined}>
      <span className="driveversiontext">
        <strong>{formatDate(row.revision.at, lang)}</strong>
        <small>{rowDetail(row, lang)}</small>
      </span>
      <Marks row={row} t={t} />
      <span className="driveversionactions">
        <IconAction
          label={named("preview")}
          icon={Eye}
          run={() => props.open(entry, row.revision)}
        />
        <IconAction
          label={named("driveExport")}
          icon={Download}
          run={() => props.save(entry, row.revision)}
        />
        {row.restorable && (
          <IconAction
            label={named("driveRestoreVersion")}
            icon={RotateCcw}
            run={() =>
              guard(() =>
                restoreVersion(props.drive, props.item.id, row.revision).catch(
                  (error) => {
                    throw readableVersionError(error, t);
                  },
                ),
              )
            }
          />
        )}
        {row.deletable && (
          <IconAction
            label={named("driveDeleteVersions")}
            icon={Trash2}
            danger
            run={() => guard(() => askToDelete(props))}
          />
        )}
      </span>
    </li>
  );
}

function VersionLines({
  rows,
  label,
  ...props
}: VersionsProps & { rows: VersionRow[]; entry: Entry; label: string }) {
  return (
    <ul className="driveversions" aria-label={label}>
      {rows.map((row) => (
        <VersionLine key={row.revision.id} {...props} row={row} />
      ))}
    </ul>
  );
}

export function VersionsPanel(props: VersionsProps) {
  const { drive, item, t, close } = props;
  const loaded = useFileState(drive, item.id);
  const listed = drive.pages.get(item.id)?.revision ?? null;
  const groups = loaded && versionRows(loaded.state, listed);

  return (
    <Panel
      title={t("driveVersionsOf").replace("{name}", item.name)}
      t={t}
      close={close}
      className="driveversionpanel"
    >
      {loaded && (
        <ConflictBanner
          drive={drive}
          id={item.id}
          state={loaded.state}
          t={t}
          lang={props.lang}
        />
      )}
      <p className="settinghint">{keptText(readRetention(drive), t)}</p>
      <button
        className="driveversionupload"
        onClick={() => props.newVersion(item)}
      >
        <FileUp />
        {t("driveNewVersion")}
      </button>
      {loaded && groups && (
        <VersionLines
          {...props}
          rows={groups.kept}
          entry={loaded.entry}
          label={t("driveVersions")}
        />
      )}
      {loaded && groups && groups.dropped.length > 0 && (
        <details className="driveversiondropped">
          <summary>
            {t("driveVersionsDropped").replace(
              "{count}",
              String(groups.dropped.length),
            )}
          </summary>
          <VersionLines
            {...props}
            rows={groups.dropped}
            entry={loaded.entry}
            label={t("driveVersionsDroppedList")}
          />
        </details>
      )}
    </Panel>
  );
}
