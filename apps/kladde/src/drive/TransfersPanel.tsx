import { useEffect, useState } from "react";
import { ArrowDownUp, Pause, Play, RotateCcw, WifiOff } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import {
  secondsLeft,
  transferKey,
  type Direction,
  type FileTransfer,
  type Pace,
} from "../files/transferPace";
import {
  pauseTransfers,
  retryTransfers,
  useTransfers,
  type Transfers,
} from "../files/useTransfers";
import { Popover } from "../ui/dialog";
import { driveItem } from "./drive";
import { formatBytes, formatDuration } from "./driveFormat";
import type { Guard } from "./guard";

const PANEL_WIDTH = 340;

interface PanelProps {
  drive: Notebook;
  transfers: Transfers;
  guard: Guard;
  t: T;
  lang: string;
}

const GROUPS: [Direction, "transfersUp" | "transfersDown"][] = [
  ["up", "transfersUp"],
  ["down", "transfersDown"],
];

function nameOf(drive: Notebook, file: FileTransfer, t: T) {
  if (file.space !== drive.id) return t("transferAttachment");
  const page = drive.pages.get(file.doc);

  return (page && driveItem(page)?.name) || t("file");
}

function progressText(
  file: FileTransfer,
  pace: Pace | undefined,
  paused: boolean,
  t: T,
  lang: string,
) {
  const amount = t("transferOf")
    .replace("{done}", formatBytes(file.done, lang))
    .replace("{total}", formatBytes(file.total, lang));
  const left = secondsLeft(file, pace);

  if (paused || !pace?.speed) return amount;
  const speed = formatBytes(pace.speed, lang) + "/s";
  const time =
    left === null
      ? []
      : [t("transferLeft").replace("{time}", formatDuration(left, lang))];

  return [amount, speed, ...time].join(" · ");
}

function TransferRow({
  file,
  props,
}: {
  file: FileTransfer;
  props: PanelProps;
}) {
  const { drive, transfers, t, lang } = props;
  const name = nameOf(drive, file, t);
  const pace = transfers.paces.get(transferKey(file));

  return (
    <li>
      <span className="drivetransfername">{name}</span>
      <progress max={file.total || 1} value={file.done} aria-label={name} />
      <small>
        {progressText(file, pace, transfers.overview.paused, t, lang)}
      </small>
    </li>
  );
}

function TransferGroups(props: PanelProps) {
  const { files } = props.transfers.overview;

  return GROUPS.map(([direction, word]) => {
    const shown = files.filter((file) => file.direction === direction);

    return (
      shown.length > 0 && (
        <section key={direction} aria-label={props.t(word)}>
          <h3>{props.t(word)}</h3>
          <ul>
            {shown.map((file) => (
              <TransferRow key={transferKey(file)} file={file} props={props} />
            ))}
          </ul>
        </section>
      )
    );
  });
}

function useOnline() {
  const [online, setOnline] = useState(() => navigator.onLine);

  useEffect(() => {
    const changed = () => setOnline(navigator.onLine);

    window.addEventListener("online", changed);
    window.addEventListener("offline", changed);

    return () => {
      window.removeEventListener("online", changed);
      window.removeEventListener("offline", changed);
    };
  }, []);

  return online;
}

function Problems({ transfers, guard, t }: PanelProps) {
  const online = useOnline();
  const { problem } = transfers.overview;

  if (!online)
    return (
      <p className="driveproblem" role="status">
        <WifiOff />
        {t("transfersOffline")}
      </p>
    );
  if (problem === "full")
    return (
      <p className="driveproblem" role="alert">
        {t("transfersServerFull")}
      </p>
    );
  if (problem !== "files") return null;

  return (
    <div className="drivetransferproblem" role="alert">
      <p className="driveproblem">{t("transfersFailed")}</p>
      <button onClick={() => guard(retryTransfers)}>
        <RotateCcw />
        {t("transfersRetry")}
      </button>
    </div>
  );
}

function TransfersPanel(props: PanelProps) {
  const { transfers, guard, t } = props;
  const { paused, files, more } = transfers.overview;
  const busy = files.length + more > 0;

  return (
    <div className="drivetransfers">
      <header>
        <h2>{t("transfers")}</h2>
        {(busy || paused) && (
          <button onClick={() => guard(() => pauseTransfers(!paused))}>
            {paused ? <Play /> : <Pause />}
            {paused ? t("transfersResume") : t("transfersPauseAll")}
          </button>
        )}
      </header>
      <Problems {...props} />
      {paused && <p className="drivenote">{t("transfersPaused")}</p>}
      {!busy && <p className="drivenote">{t("transfersNone")}</p>}
      <TransferGroups {...props} />
      {more > 0 && (
        <p className="drivenote">
          {t("transfersMore").replace("{count}", String(more))}
        </p>
      )}
    </div>
  );
}

export function TransfersButton(props: Omit<PanelProps, "transfers">) {
  const transfers = useTransfers();
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  const { files, more, problem } = transfers.overview;
  const count = files.length + more;
  const title = props.t("transfers");

  return (
    <>
      <button
        className="drivetransfersbutton"
        aria-label={count ? title + " (" + count + ")" : title}
        title={title}
        aria-haspopup="dialog"
        onClick={(e) => setAnchor(e.currentTarget.getBoundingClientRect())}
      >
        <ArrowDownUp />
        {(count > 0 || problem) && (
          <span className="drivebadge" data-problem={problem ?? undefined}>
            {count || "!"}
          </span>
        )}
      </button>
      {anchor && (
        <Popover
          anchor={anchor}
          label={title}
          close={() => setAnchor(null)}
          width={PANEL_WIDTH}
        >
          <TransfersPanel {...props} transfers={transfers} />
        </Popover>
      )}
    </>
  );
}
