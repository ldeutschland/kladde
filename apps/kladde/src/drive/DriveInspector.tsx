import { useEffect, useState } from "react";
import { X } from "lucide-react";
import type { T, Word } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { childPages, drivePlace, type DriveItem } from "./drive";
import { formatBytes, formatDate } from "./driveFormat";
import { extensionOf } from "./driveKinds";
import { DriveThumb } from "./DriveThumb";
import { ConflictBanner } from "./ConflictBanner";
import { useDocChanges } from "./docChanges";
import { useFileState } from "./useFileState";
import { linkedIn, type LinkedPage } from "./driveLinkCopy";
import { recognized, type Recognition, type TextState } from "./searching";

interface InspectorProps {
  drive: Notebook;
  chosen: DriveItem[];
  t: T;
  lang: string;
  close: () => void;
  versions?: (item: DriveItem) => void;
  notebook?: string;
  openPage?: (id: string) => void;
}

function useFileFacts(drive: Notebook, item: DriveItem) {
  const loaded = useFileState(drive, item.id);

  if (item.kind !== "file" || !loaded) return null;
  const { state } = loaded;

  return {
    state,
    versions: state.revisions.filter((revision) => !revision.dropped).length,
  };
}

function useLinkedIn(drive: Notebook, item: DriveItem) {
  const [links, setLinks] = useState<LinkedPage[]>([]);

  useEffect(() => {
    let live = true;

    setLinks([]);
    linkedIn(drive.id, item.id).then(
      (found) => live && setLinks(found),
      () => live && setLinks([]),
    );

    return () => {
      live = false;
    };
  }, [drive, item.id]);

  return links;
}

function LinkedIn({
  links,
  notebook,
  openPage,
  t,
}: {
  links: LinkedPage[];
  notebook?: string;
  openPage?: (id: string) => void;
  t: T;
}) {
  if (!links.length) return null;

  return (
    <section className="drivelinkedin" aria-label={t("driveLinkedIn")}>
      <h3>{t("driveLinkedIn")}</h3>
      <ul>
        {links.map((link) => (
          <li key={link.id}>
            {link.space === notebook && openPage ? (
              <button onClick={() => openPage(link.id)}>
                {link.title || t("untitled")}
              </button>
            ) : (
              <span>
                {link.title || t("untitled")}{" "}
                <small>({t("driveOtherNotebook")})</small>
              </span>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

function kindOf(item: DriveItem, t: T) {
  if (item.kind === "folder") return t("driveFolder");

  return extensionOf(item.name).toUpperCase() || item.type || "—";
}

const TEXT_WORDS: Record<TextState, Word> = {
  found: "driveTextFound",
  none: "driveTextNone",
  reading: "driveTextReading",
  waiting: "driveTextWaiting",
};

function useRecognition(drive: Notebook, item: DriveItem) {
  const [found, setFound] = useState<Recognition | null>(null);
  const changes = useDocChanges(item.id);

  useEffect(() => setFound(null), [drive, item.id, item.revision]);

  useEffect(() => {
    let live = true;

    if (item.kind === "file")
      recognized(drive, item).then(
        (recognition) => live && setFound(recognition),
        () => live && setFound(null),
      );

    return () => {
      live = false;
    };
  }, [drive, item.id, item.kind, item.revision, changes]);

  return found;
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
  versions,
  notebook,
  openPage,
}: Omit<InspectorProps, "chosen" | "close"> & { item: DriveItem }) {
  const facts = useFileFacts(drive, item);
  const links = useLinkedIn(drive, item);
  const recognition = useRecognition(drive, item);
  const size =
    item.kind === "file"
      ? formatBytes(item.size, lang)
      : t("driveItemCount").replace(
          "{count}",
          String(childPages(drive, item.id).length),
        );

  return (
    <>
      <DriveThumb space={drive.id} item={item} className="driveinspectthumb" />
      <h2>{item.name}</h2>
      {facts && (
        <ConflictBanner
          drive={drive}
          id={item.id}
          state={facts.state}
          t={t}
          lang={lang}
        />
      )}
      <dl>
        <Fact label={t("driveKind")} value={kindOf(item, t)} />
        <Fact label={t("driveSize")} value={size} />
        <Fact
          label={t("driveModified")}
          value={formatDate(item.modified, lang)}
        />
        <Fact
          label={t("driveLocation")}
          value={drivePlace(drive, item.parent, t("drive"))}
        />
        {facts && !versions && (
          <Fact label={t("driveVersions")} value={String(facts.versions)} />
        )}
        {facts && versions && (
          <>
            <dt>{t("driveVersions")}</dt>
            <dd>
              <button
                className="driveversionslink"
                onClick={() => versions(item)}
              >
                {facts.versions}
              </button>
            </dd>
          </>
        )}
        {recognition && (
          <Fact
            label={t("driveTextStatus")}
            value={t(TEXT_WORDS[recognition.text])}
          />
        )}
        {recognition && recognition.labels.length > 0 && (
          <Fact
            label={t("driveLabels")}
            value={recognition.labels.join(", ")}
          />
        )}
      </dl>
      <LinkedIn links={links} notebook={notebook} openPage={openPage} t={t} />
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
