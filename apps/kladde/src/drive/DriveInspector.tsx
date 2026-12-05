import { useEffect, useState } from "react";
import { TriangleAlert, X } from "lucide-react";
import type { T } from "../locale/locale";
import { treeParent, type Notebook } from "../notebook/notebook";
import { driveItem, folderTrail, type DriveItem } from "./drive";
import { formatBytes, formatDate } from "./driveFormat";
import { extensionOf } from "./driveLayout";
import { DriveThumb } from "./DriveThumb";
import { fileState } from "./revisions";

interface InspectorProps {
  drive: Notebook;
  chosen: DriveItem[];
  t: T;
  lang: string;
  close: () => void;
}

interface FileFacts {
  versions: number;
  conflict: boolean;
}

function useFileFacts(drive: Notebook, item: DriveItem) {
  const [facts, setFacts] = useState<FileFacts | null>(null);

  useEffect(() => {
    let live = true;

    setFacts(null);
    if (item.kind === "file")
      drive.load(item.id).then(
        (entry) => {
          const state = fileState(entry);
          const kept = state.revisions.filter((revision) => !revision.dropped);

          if (live)
            setFacts({ versions: kept.length, conflict: state.conflict });
        },
        () => live && setFacts(null),
      );

    return () => {
      live = false;
    };
  }, [drive, item.id, item.kind, item.revision]);

  return facts;
}

function childCount(drive: Notebook, folder: string) {
  return [...drive.pages.values()].filter(
    (page) => !page.archived && treeParent(drive.pages, page) === folder,
  ).length;
}

function kindOf(item: DriveItem, t: T) {
  if (item.kind === "folder") return t("driveFolder");

  return extensionOf(item.name).toUpperCase() || item.type || "—";
}

function placeOf(drive: Notebook, item: DriveItem, t: T) {
  const trail = folderTrail(drive, item.parent).flatMap(
    (page) => driveItem(page)?.name ?? [],
  );

  return [t("drive"), ...trail].join(" / ");
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </>
  );
}

function OneItem({
  drive,
  item,
  t,
  lang,
}: Omit<InspectorProps, "chosen" | "close"> & { item: DriveItem }) {
  const facts = useFileFacts(drive, item);
  const size =
    item.kind === "file"
      ? formatBytes(item.size, lang)
      : t("driveItemCount").replace(
          "{count}",
          String(childCount(drive, item.id)),
        );

  return (
    <>
      <DriveThumb space={drive.id} item={item} className="driveinspectthumb" />
      <h2>{item.name}</h2>
      {facts?.conflict && (
        <p className="driveconflict" role="note">
          <TriangleAlert />
          {t("driveConflict")}
        </p>
      )}
      <dl>
        <Fact label={t("driveKind")} value={kindOf(item, t)} />
        <Fact label={t("driveSize")} value={size} />
        <Fact
          label={t("driveModified")}
          value={formatDate(item.modified, lang)}
        />
        <Fact label={t("driveLocation")} value={placeOf(drive, item, t)} />
        {facts && (
          <Fact label={t("driveVersions")} value={String(facts.versions)} />
        )}
      </dl>
    </>
  );
}

function Summary({ chosen, t, lang }: Omit<InspectorProps, "drive" | "close">) {
  if (!chosen.length)
    return <p className="drivenote">{t("driveNothingSelected")}</p>;
  const bytes = chosen.reduce((sum, item) => sum + item.size, 0);

  return (
    <>
      <h2>{t("driveSelected").replace("{count}", String(chosen.length))}</h2>
      <dl>
        <Fact label={t("driveSize")} value={formatBytes(bytes, lang)} />
      </dl>
    </>
  );
}

export function DriveInspector(props: InspectorProps) {
  const { chosen, t, close } = props;

  return (
    <aside className="driveinspector" aria-label={t("driveInfo")}>
      <button
        className="driveinspectclose"
        aria-label={t("close")}
        title={t("close")}
        onClick={close}
      >
        <X />
      </button>
      {chosen.length === 1 ? (
        <OneItem {...props} item={chosen[0]} />
      ) : (
        <Summary {...props} />
      )}
    </aside>
  );
}
