import { useState } from "react";
import { TriangleAlert } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { headsOf, keepBoth } from "./conflicts";
import { keepVersion } from "./drive";
import { formatDate } from "./driveFormat";
import { problemText } from "./guard";
import type { FileState, Revision } from "./revisions";
import { readableVersionError } from "./useVersionUpload";
import { deviceName } from "./versionList";

interface BannerProps {
  drive: Notebook;
  id: string;
  state: FileState;
  t: T;
  lang: string;
}

function headLabel(revision: Revision, lang: string) {
  return [formatDate(revision.at, lang), deviceName(revision.by)]
    .filter(Boolean)
    .join(" · ");
}

function useResolving(t: T) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const run = (work: () => Promise<unknown>) => {
    setBusy(true);
    setProblem("");
    work()
      .catch((error) => setProblem(problemText(readableVersionError(error, t))))
      .finally(() => setBusy(false));
  };

  return { busy, problem, run };
}

export function ConflictBanner({ drive, id, state, t, lang }: BannerProps) {
  const { busy, problem, run } = useResolving(t);

  if (state.heads.length < 2) return null;

  return (
    <section
      className="driveconflictbanner"
      aria-label={t("driveConflictMark")}
    >
      <p>
        <TriangleAlert />
        {t("driveConflictExplain")}
      </p>
      <ul>
        {headsOf(state).map((head) => (
          <li key={head.id}>
            <span>
              {headLabel(head, lang)}
              {head.id === state.current?.id && (
                <small>{t("driveConflictShown")}</small>
              )}
            </span>
            <button
              disabled={busy}
              aria-label={`${t("driveKeepThis")}: ${headLabel(head, lang)}`}
              onClick={() => run(() => keepVersion(drive, id, head))}
            >
              {t("driveKeepThis")}
            </button>
          </li>
        ))}
      </ul>
      <button
        className="drivekeepboth"
        disabled={busy}
        onClick={() =>
          run(() => keepBoth(drive, id, lang, t("driveConflictMark")))
        }
      >
        {t("driveKeepBoth")}
      </button>
      {problem && <p role="alert">{problem}</p>}
    </section>
  );
}
