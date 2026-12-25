import { useCallback, useEffect, useState } from "react";
import { DatabaseBackup, History, LoaderCircle } from "lucide-react";
import type { T, Word } from "../locale/locale";
import { Panel, useAsk, type Ask } from "../ui/dialog";
import { ActionRow } from "../ui/ActionRow";
import {
  listSnapshots,
  restoreSnapshot,
  snapshotKind,
  snapshotProblem,
  takeSnapshot,
  type Snapshot,
  type SnapshotOverview,
} from "./snapshots";

const MEGABYTE = 1024 * 1024;

interface SnapshotProps {
  t: T;
  ask: Ask;
  lang: string;
  prepare: () => Promise<void>;
}

type SnapshotState = ReturnType<typeof useSnapshots>;

function useSnapshots() {
  const [overview, setOverview] = useState<SnapshotOverview | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const [reopening, setReopening] = useState(false);
  const load = useCallback(async () => setOverview(await listSnapshots()), []);
  const attempt = useCallback(async (work: () => Promise<unknown>) => {
    setBusy(true);
    setProblem("");

    try {
      await work();
    } catch (failure) {
      setProblem(String(failure));
    }

    setBusy(false);
  }, []);

  useEffect(() => {
    void attempt(load);
  }, [attempt, load]);

  return { overview, busy, problem, reopening, setReopening, load, attempt };
}

export function useHasSnapshots() {
  const [found, setFound] = useState(false);

  useEffect(() => {
    void listSnapshots()
      .then((overview) => setFound(overview.snapshots.length > 0))
      .catch(() => setFound(false));
  }, []);

  return found;
}

function dateOf(time: number, lang: string) {
  const format = { dateStyle: "medium", timeStyle: "short" } as const;

  return new Intl.DateTimeFormat(lang, format).format(new Date(time));
}

function counted(count: number, one: Word, many: Word, t: T) {
  return t(count === 1 ? one : many).replace("{n}", String(count));
}

function contentsOf(snapshot: Snapshot, t: T) {
  const { contents } = snapshot;

  if (!contents) return t("snapshotUnreadable");

  return [
    counted(contents.notebooks, "snapshotNotebook", "snapshotNotebooks", t),
    counted(contents.pages, "snapshotPage", "snapshotPages", t),
  ].join(", ");
}

function details(snapshot: Snapshot, t: T, lang: string) {
  const size = new Intl.NumberFormat(lang, { maximumFractionDigits: 1 });

  return [
    snapshotKind(snapshot.kind, t),
    contentsOf(snapshot, t),
    size.format(snapshot.bytes / MEGABYTE) + " MB",
  ].join(" · ");
}

async function restore(
  snapshot: Snapshot,
  props: SnapshotProps,
  state: SnapshotState,
) {
  const { t, ask, lang } = props;
  const agreed = await ask(
    t("snapshotRestoreAsk").replace("{date}", dateOf(snapshot.time, lang)),
    undefined,
    { detail: t("snapshotRestoreDetail"), action: t("restore"), danger: true },
  );

  if (!agreed) return;
  await state.attempt(async () => {
    await props.prepare().catch(() => {});
    await restoreSnapshot(snapshot.id);
    state.setReopening(true);
  });
}

function statusText(state: SnapshotState, t: T) {
  const last = state.overview?.problem;

  if (state.reopening) return t("snapshotReopening");
  if (state.problem) return snapshotProblem(state.problem, t);
  if (state.busy) return t("snapshotWorking");
  if (!last) return "";

  return t("snapshotLastFailed").replace("{problem}", snapshotProblem(last, t));
}

function SnapshotStatus({ state, t }: { state: SnapshotState; t: T }) {
  const text = statusText(state, t);
  const waiting = state.busy || state.reopening;

  if (!text) return null;

  return (
    <p className="transferstatus" role={waiting ? "status" : "alert"}>
      {waiting && <LoaderCircle className="spin" aria-hidden="true" />}
      {text}
    </p>
  );
}

function SnapshotRow({
  snapshot,
  props,
  state,
}: {
  snapshot: Snapshot;
  props: SnapshotProps;
  state: SnapshotState;
}) {
  const { t, lang } = props;
  const blocked = state.busy || state.reopening || !snapshot.contents;

  return (
    <li>
      <History aria-hidden="true" />
      <span className="grow">
        <span>{dateOf(snapshot.time, lang)}</span>
        <small>{details(snapshot, t, lang)}</small>
      </span>
      <button
        disabled={blocked}
        onClick={() => void restore(snapshot, props, state)}
      >
        {t("restore")}
      </button>
    </li>
  );
}

function SnapshotList({
  props,
  state,
}: {
  props: SnapshotProps;
  state: SnapshotState;
}) {
  if (!state.overview) return null;
  const { snapshots } = state.overview;

  if (!snapshots.length)
    return <p className="muted">{props.t("snapshotNone")}</p>;

  return (
    <ul className="snapshotlist">
      {snapshots.map((snapshot) => (
        <SnapshotRow
          key={snapshot.id}
          snapshot={snapshot}
          props={props}
          state={state}
        />
      ))}
    </ul>
  );
}

export function Snapshots(props: SnapshotProps) {
  const state = useSnapshots();
  const { t } = props;
  const take = () =>
    state.attempt(async () => {
      await takeSnapshot();
      await state.load();
    });

  return (
    <div className="transfer">
      <SnapshotStatus state={state} t={t} />
      <section>
        <p className="muted">{t("snapshotsInfo")}</p>
        <ActionRow
          icon={DatabaseBackup}
          label={t("snapshotTake")}
          hint={t("snapshotTakeHint")}
          disabled={state.busy || state.reopening}
          run={() => void take()}
        />
      </section>
      <section>
        <h3>{t("snapshotList")}</h3>
        <SnapshotList props={props} state={state} />
      </section>
    </div>
  );
}

export function SnapshotsPanel({
  t,
  lang,
  close,
}: {
  t: T;
  lang: string;
  close: () => void;
}) {
  const [ask, asking] = useAsk(t);

  return (
    <>
      <Panel
        title={t("snapshots")}
        t={t}
        close={close}
        className="transferpanel"
      >
        <Snapshots t={t} ask={ask} lang={lang} prepare={async () => {}} />
      </Panel>
      {asking}
    </>
  );
}
