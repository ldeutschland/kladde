import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowDownUp,
  CircleStop,
  HardDrive,
  LoaderCircle,
  Pause,
  Play,
  RotateCcw,
  WifiOff,
  X,
} from "lucide-react";
import type { T, Word } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import {
  secondsLeft,
  transferKey,
  type Direction,
  type FileTransfer,
  type Pace,
} from "../files/transferPace";
import { jobKey, type TransferJob } from "../files/transferJobs";
import {
  cancelFileTransfer,
  changeFileTransfer,
  pauseTransfers,
  refreshTransfers,
  retryTransfers,
  useTransfers,
  type FileAction,
  type Transfers,
} from "../files/useTransfers";
import { Popover, useAsk } from "../ui/dialog";
import { cancelTransfers, type Cancelled } from "./cancelling";
import { driveItem } from "./drive";
import { formatBytes, formatDuration } from "./driveFormat";
import type { Guard } from "./guard";
import {
  importShare,
  stopImports,
  useImportProgress,
  type ImportProgress,
} from "./importProgress";
import {
  overallSecondsLeft,
  overallShare,
  overallSpeed,
} from "./transferSummary";

const PANEL_WIDTH = 360;

interface PanelProps {
  drive: Notebook;
  transfers: Transfers;
  guard: Guard;
  t: T;
  lang: string;
}

interface Row {
  key: string;
  space: string;
  doc: string;
  direction: Direction;
  running: FileTransfer | null;
  job: TransferJob | null;
}

type Group = "up" | "down" | "failed";

const GROUPS: [Group, Word][] = [
  ["up", "transfersUp"],
  ["down", "transfersDown"],
  ["failed", "transfersFailedGroup"],
];

const HOLD_WORDS: Record<NonNullable<TransferJob["hold"]>, Word> = {
  network: "transferHoldNetwork",
  wifi: "transferHoldWifi",
  device: "transferHoldDevice",
  power: "transferHoldPower",
  processing: "transferHoldProcessing",
};

function rowsOf({ overview, jobs }: Transfers): Row[] {
  const known = new Map(jobs.jobs.map((job) => [jobKey(job), job]));
  const running: Row[] = overview.files.map((file) => ({
    ...file,
    key: transferKey(file),
    running: file,
    job: known.get(transferKey(file)) ?? null,
  }));
  const shown = new Set(running.map((row) => row.key));
  const waiting: Row[] = jobs.jobs
    .filter((job) => !shown.has(jobKey(job)))
    .map((job) => ({ ...job, key: jobKey(job), running: null, job }));

  return [...running, ...waiting];
}

function groupOf(row: Row): Group {
  return row.job?.state === "failed" ? "failed" : row.direction;
}

export function pendingCount(transfers: Transfers) {
  return (
    rowsOf(transfers).length + transfers.overview.more + transfers.jobs.more
  );
}

function importing(progress: ImportProgress) {
  return progress.preparing || progress.left > 0;
}

function nameOf(drive: Notebook, row: Row, t: T) {
  if (row.space !== drive.id) return t("transferAttachment");
  const page = drive.pages.get(row.doc);

  return (page && driveItem(page)?.name) || t("file");
}

function amountText(
  amount: Pick<FileTransfer, "done" | "total">,
  t: T,
  lang: string,
) {
  return t("transferOf")
    .replace("{done}", formatBytes(amount.done, lang))
    .replace("{total}", formatBytes(amount.total, lang));
}

function paceTexts(speed: number, left: number | null, t: T, lang: string) {
  if (!speed) return [];
  const time =
    left === null
      ? []
      : [t("transferLeft").replace("{time}", formatDuration(left, lang))];

  return [formatBytes(speed, lang) + "/s", ...time];
}

function progressText(
  file: FileTransfer,
  pace: Pace | undefined,
  paused: boolean,
  t: T,
  lang: string,
) {
  if (!file.done)
    return [formatBytes(file.total, lang), t("transferQueued")].join(" · ");
  const amount = amountText(file, t, lang);

  if (paused) return amount;
  if (pace?.stalled) return [amount, t("transferQueued")].join(" · ");
  const left = secondsLeft(file, pace);

  return [amount, ...paceTexts(pace?.speed ?? 0, left, t, lang)].join(" · ");
}

function stateText(job: TransferJob, t: T) {
  if (job.state === "failed") return t("transferFailedOne");
  if (job.state === "paused") return t("transferPausedOne");

  return t(job.hold ? HOLD_WORDS[job.hold] : "transferQueued");
}

function fileAction(row: Row): FileAction | null {
  if (row.job?.state === "failed") return "retry";
  if (row.job?.state === "paused") return "resume";
  if (row.job || row.direction === "up") return "pause";

  return null;
}

const ACTION_LOOKS: Record<FileAction, [Word, typeof Pause]> = {
  pause: ["transferPause", Pause],
  resume: ["transfersResume", Play],
  retry: ["transferRetry", RotateCcw],
};

function RowActions({ row, props }: { row: Row; props: PanelProps }) {
  const { guard, t } = props;
  const name = nameOf(props.drive, row, t);
  const action = fileAction(row);
  const cancellable = row.direction === "down";

  if (row.space !== props.drive.id) return null;

  return (
    <span className="drivetransferactions">
      {action && (
        <RowButton
          word={ACTION_LOOKS[action][0]}
          Icon={ACTION_LOOKS[action][1]}
          name={name}
          t={t}
          run={() =>
            guard(() => changeFileTransfer(action, row.doc, row.direction))
          }
        />
      )}
      {cancellable && (
        <RowButton
          word="cancel"
          Icon={X}
          name={name}
          t={t}
          run={() => guard(() => cancelFileTransfer(row.doc))}
        />
      )}
    </span>
  );
}

function RowButton({
  word,
  Icon,
  name,
  t,
  run,
}: {
  word: Word;
  Icon: typeof Pause;
  name: string;
  t: T;
  run: () => void;
}) {
  return (
    <button aria-label={`${t(word)}: ${name}`} title={t(word)} onClick={run}>
      <Icon />
    </button>
  );
}

function TransferRow({ row, props }: { row: Row; props: PanelProps }) {
  const { drive, transfers, t, lang } = props;
  const name = nameOf(drive, row, t);
  const { running, job } = row;
  const pace = running ? transfers.paces.get(row.key) : undefined;
  const text = running
    ? progressText(running, pace, transfers.overview.paused, t, lang)
    : job && stateText(job, t);

  return (
    <li data-state={job?.state ?? "running"}>
      <span className="drivetransferhead">
        <span className="drivetransfername">{name}</span>
        <RowActions row={row} props={props} />
      </span>
      {running && (
        <progress
          max={running.total || 1}
          value={running.done}
          aria-label={name}
          aria-valuetext={text || undefined}
        />
      )}
      <small>{text}</small>
    </li>
  );
}

function TransferGroups(props: PanelProps) {
  const rows = rowsOf(props.transfers);

  return GROUPS.map(([group, word]) => {
    const shown = rows.filter((row) => groupOf(row) === group);

    return (
      shown.length > 0 && (
        <section key={group} aria-label={props.t(word)}>
          <h3>{props.t(word)}</h3>
          <ul>
            {shown.map((row) => (
              <TransferRow key={row.key} row={row} props={props} />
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

function Notice({ Icon, word, t }: { Icon?: typeof Pause; word: Word; t: T }) {
  return (
    <p className="driveproblem" role="status">
      {Icon && <Icon />}
      {t(word)}
    </p>
  );
}

function Problems({ transfers, guard, t }: PanelProps) {
  const online = useOnline();
  const { problem } = transfers.overview;

  if (!online || problem === "network")
    return <Notice Icon={WifiOff} word="transfersOffline" t={t} />;
  if (problem === "full") return <Notice word="transfersServerFull" t={t} />;
  if (problem === "device")
    return <Notice Icon={HardDrive} word="transfersDeviceFull" t={t} />;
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

function filesWord(count: number, t: T) {
  return count === 1
    ? t("transfersFileOne")
    : t("transfersFiles").replace("{count}", String(count));
}

function summaryText(transfers: Transfers, t: T, lang: string) {
  const { overview, pace } = transfers;
  const sizes = overview.total ? [amountText(overview, t, lang)] : [];
  const speed = overallSpeed(overview, pace);
  const left = overallSecondsLeft(overview, pace);

  return [
    filesWord(pendingCount(transfers), t),
    ...sizes,
    ...paceTexts(speed, left, t, lang),
  ].join(" · ");
}

function Summary({ transfers, t, lang }: PanelProps) {
  const text = summaryText(transfers, t, lang);
  const share = overallShare(transfers.overview);

  return (
    <div className="drivetransfersummary">
      <progress
        max={1}
        value={share}
        aria-label={t("transfers")}
        aria-valuetext={text}
      />
      <small>{text}</small>
    </div>
  );
}

function addingText(progress: ImportProgress, t: T) {
  if (!progress.files) return t("drivePreparing");

  return t("transfersAddingOf")
    .replace("{done}", String(progress.files - progress.left))
    .replace("{total}", String(progress.files));
}

function Adding({ progress, t }: { progress: ImportProgress; t: T }) {
  const text = addingText(progress, t);

  return (
    <section className="driveadding" aria-label={t("transfersAdding")}>
      <h3>{t("transfersAdding")}</h3>
      <span className="drivetransferhead">
        <span className="drivetransfername">{text}</span>
        <button
          aria-label={t("transfersStopAdding")}
          title={t("transfersStopAdding")}
          onClick={stopImports}
        >
          <CircleStop />
        </button>
      </span>
      <progress
        max={1}
        value={progress.files ? importShare(progress) : undefined}
        aria-label={t("transfersAdding")}
        aria-valuetext={text}
      />
    </section>
  );
}

function cancelledText(cancelled: Cancelled, t: T) {
  const parts: [number, Word][] = [
    [cancelled.erased, "transfersCancelledErased"],
    [cancelled.paused, "transfersCancelledPaused"],
    [cancelled.downloads, "transfersCancelledDownloads"],
  ];
  const named = parts.flatMap(([count, word]) =>
    count ? [t(word).replace("{count}", String(count))] : [],
  );

  return [t("transfersCancelled"), ...named].join(" ");
}

function useCancelAll({ drive, guard, t }: PanelProps) {
  const [ask, asking] = useAsk(t);
  const [cancelling, setCancelling] = useState(false);
  const [result, setResult] = useState("");
  const cancel = () =>
    guard(async () => {
      const wanted = await ask(t("transfersCancelQuestion"), undefined, {
        detail: t("transfersCancelDetail"),
        action: t("transfersCancelAction"),
        danger: true,
      });

      if (!wanted) return;
      setCancelling(true);

      try {
        setResult(cancelledText(await cancelTransfers(drive), t));
      } finally {
        setCancelling(false);
        await refreshTransfers();
      }
    });

  return { cancel, cancelling, result, asking };
}

function Controls({
  paused,
  cancelAll,
  props,
}: {
  paused: boolean;
  cancelAll: ReturnType<typeof useCancelAll>;
  props: PanelProps;
}) {
  const { guard, t } = props;

  return (
    <div className="drivetransfercontrols">
      <button onClick={() => guard(() => pauseTransfers(!paused))}>
        {paused ? <Play /> : <Pause />}
        {paused ? t("transfersResume") : t("transfersPauseAll")}
      </button>
      <button
        className="danger"
        disabled={cancelAll.cancelling}
        onClick={cancelAll.cancel}
      >
        {cancelAll.cancelling ? <LoaderCircle className="spin" /> : <X />}
        {t("transfersCancelAll")}
      </button>
    </div>
  );
}

function TransfersPanel(props: PanelProps) {
  const { transfers, t } = props;
  const { paused } = transfers.overview;
  const more = transfers.overview.more + transfers.jobs.more;
  const progress = useImportProgress();
  const cancelAll = useCancelAll(props);
  const busy = pendingCount(transfers) > 0;
  const adding = importing(progress);

  return (
    <div className="drivetransfers">
      <header>
        <h2>{t("transfers")}</h2>
        {(busy || paused || adding) && (
          <Controls paused={paused} cancelAll={cancelAll} props={props} />
        )}
      </header>
      {busy && <Summary {...props} />}
      <Problems {...props} />
      {paused && <p className="drivenote">{t("transfersPaused")}</p>}
      {cancelAll.result && (
        <p className="drivenote" role="status">
          {cancelAll.result}
        </p>
      )}
      {!busy && !adding && <p className="drivenote">{t("transfersNone")}</p>}
      {adding && <Adding progress={progress} t={t} />}
      <TransferGroups {...props} />
      {more > 0 && (
        <p className="drivenote">
          {t("transfersMore").replace("{count}", String(more))}
        </p>
      )}
      {cancelAll.asking}
    </div>
  );
}

function useTransferNews(count: number, problem: string | null, t: T) {
  const [news, setNews] = useState("");
  const before = useRef({ count, problem });

  useEffect(() => {
    const was = before.current;

    before.current = { count, problem };
    if (problem && problem !== was.problem) setNews(t("driveTransfersProblem"));
    else if (!count && was.count) setNews(t("driveTransfersDone"));
  }, [count, problem, t]);

  return news;
}

function buttonLabel(title: string, count: number, problem: boolean, t: T) {
  const counted = count ? title + " (" + count + ")" : title;

  return problem ? counted + ", " + t("driveTransfersProblem") : counted;
}

function percentOf(transfers: Transfers) {
  return Math.floor(overallShare(transfers.overview) * 100);
}

function capsuleText(transfers: Transfers, count: number, t: T) {
  const { overview, jobs } = transfers;
  const up =
    overview.files.some((file) => file.direction === "up") ||
    jobs.jobs.some((job) => job.direction === "up");

  return t(count === 1 ? "driveCapsuleOne" : "driveCapsule")
    .replace("{arrow}", up ? "↑" : "↓")
    .replace("{count}", String(count))
    .replace("{percent}", String(percentOf(transfers)));
}

function pillText(
  transfers: Transfers,
  count: number,
  progress: ImportProgress,
  t: T,
) {
  if (importing(progress))
    return progress.left
      ? t("driveAddingShort").replace("{count}", String(progress.left))
      : t("drivePreparingShort");
  if (!count) return "";
  if (transfers.overview.paused) return t("transferPausedOne");

  return capsuleText(transfers, count, t);
}

function PillIcon({ problem, active }: { problem: boolean; active: boolean }) {
  if (problem) return <AlertTriangle aria-hidden="true" />;
  if (active) return <LoaderCircle className="spin" aria-hidden="true" />;

  return <ArrowDownUp aria-hidden="true" />;
}

export function TransfersButton(props: Omit<PanelProps, "transfers">) {
  const transfers = useTransfers();
  const progress = useImportProgress();
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  const { problem, paused } = transfers.overview;
  const count = pendingCount(transfers);
  const title = props.t("transfers");
  const news = useTransferNews(count, problem ?? null, props.t);
  const text = pillText(transfers, count, progress, props.t);
  const active = !!text && !paused;

  return (
    <>
      <span className="hidden" role="status">
        {news}
      </span>
      <button
        className="drivetransfersbutton"
        aria-label={buttonLabel(title, count, !!problem, props.t)}
        title={title}
        aria-haspopup="dialog"
        data-active={active || undefined}
        data-problem={problem ?? undefined}
        onClick={(e) => setAnchor(e.currentTarget.getBoundingClientRect())}
      >
        <PillIcon problem={!!problem} active={active} />
        {text && <span className="drivepilltext">{text}</span>}
        {problem && (
          <span className="drivebadge" data-problem={problem}>
            !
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

function capsuleLabel(transfers: Transfers, count: number, t: T) {
  return t("driveCapsuleLabel")
    .replace("{count}", String(count))
    .replace("{percent}", String(percentOf(transfers)));
}

export function TransfersCapsule(props: Omit<PanelProps, "transfers">) {
  const transfers = useTransfers();
  const progress = useImportProgress();
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  const count = pendingCount(transfers);
  const title = props.t("transfers");
  const text = pillText(transfers, count, progress, props.t);

  if (!text && !anchor) return null;

  return (
    <>
      <button
        className="drivecapsule"
        aria-label={count ? capsuleLabel(transfers, count, props.t) : text}
        aria-haspopup="dialog"
        data-problem={transfers.overview.problem ?? undefined}
        onClick={(e) => setAnchor(e.currentTarget.getBoundingClientRect())}
      >
        {text}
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
