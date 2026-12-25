import { useState } from "react";
import { ChevronRight, ScanSearch } from "lucide-react";
import type { Notebook } from "../notebook/notebook";
import type { T } from "../locale/locale";
import type { Ask } from "../ui/dialog";
import { LoadingLine } from "../ui/LoadingLine";
import { SwitchItem } from "../ui/SwitchItem";
import { failureText } from "../ai/localModel";
import {
  modelName,
  useLocalModels,
  type LocalModelInfo,
} from "../ai/localModels";
import {
  gigabytes,
  ModelAction,
  startDownload,
  type ModelActions,
} from "../agentPanel/LocalModels";
import {
  defaultSearchMode,
  modeWord,
  pauseSemantic,
  rebuildSemantic,
  SEARCH_MODEL_ID,
  SEARCH_MODES,
  semanticLabel,
  setDefaultSearchMode,
  setSemantic,
  useSemanticStatus,
  type SemanticStatus,
} from "./semantic";

const counts = new Intl.NumberFormat();
const DOWNLOADABLE = new Set(["missing", "partial"]);
const isSearchModel = (id: string) => id === SEARCH_MODEL_ID;

interface Controls {
  book: Notebook;
  status: SemanticStatus;
  model: LocalModelInfo | undefined;
  ask: Ask;
  t: T;
  fail: (reason: string) => void;
  refresh: () => Promise<void>;
}

async function attempt(controls: Controls, work: () => Promise<unknown>) {
  controls.fail("");

  try {
    await work();
  } catch (error) {
    controls.fail(String(error));
  }

  await controls.refresh();
}

async function turnOff({ book, status, ask, t }: Controls) {
  const agreed =
    status.passages === 0 ||
    (await ask(t("semanticOffAsk"), undefined, {
      detail: t("semanticOffDetail"),
      action: t("semanticTurnOff"),
    }));

  if (agreed) await setSemantic(book.id, false);
}

async function turnOn({ book, model, t }: Controls) {
  await setSemantic(book.id, true);
  if (model && DOWNLOADABLE.has(model.state)) await startDownload(model, t);
}

function toggle(controls: Controls) {
  const change = controls.status.enabled ? turnOff : turnOn;

  return attempt(controls, () => change(controls));
}

async function rebuild(controls: Controls) {
  const { book, ask, t } = controls;
  const agreed = await ask(t("semanticRebuildAsk"), undefined, {
    detail: t("semanticRebuildDetail"),
    action: t("semanticRebuild"),
  });

  if (agreed) await attempt(controls, () => rebuildSemantic(book.id));
}

function progressText(status: SemanticStatus, t: T) {
  return t("semanticProgress")
    .replace("{done}", counts.format(status.done))
    .replace("{total}", counts.format(status.total))
    .replace("{passages}", counts.format(status.passages));
}

function IndexActions({ controls }: { controls: Controls }) {
  const { status, t } = controls;
  const retry = !!status.failure && !status.paused;

  return (
    <div className="semanticactions">
      <button
        onClick={() =>
          void attempt(controls, () => pauseSemantic(!status.paused))
        }
      >
        {t(status.paused ? "semanticResume" : "semanticPause")}
      </button>
      {retry && (
        <button
          onClick={() => void attempt(controls, () => pauseSemantic(false))}
        >
          {t("retry")}
        </button>
      )}
      <button onClick={() => void rebuild(controls)}>
        {t("semanticRebuild")}
      </button>
    </div>
  );
}

function IndexStatus({ controls }: { controls: Controls }) {
  const { status, t } = controls;

  return (
    <div className="semanticstatus">
      <div className="settingrow">
        <span>{t("semanticIndex")}</span>
        <span className={"syncbadge " + status.phase} role="status">
          {semanticLabel(status, t)}
        </span>
      </div>
      <progress
        max={Math.max(status.total, 1)}
        value={status.done}
        aria-label={t("semanticIndex")}
      />
      <small>{progressText(status, t)}</small>
      {status.failure && <p role="alert">{status.failure}</p>}
      <IndexActions controls={controls} />
      <p className="settinghint">{t("semanticPauseHint")}</p>
    </div>
  );
}

function SearchModel({
  model,
  actions,
}: {
  model: LocalModelInfo;
  actions: ModelActions;
}) {
  return (
    <div className="localmodel">
      <div className="modelchoice">
        <strong>{modelName(model.id)}</strong>
        <small>
          {gigabytes(model.bytes)} · {actions.t("modelSearch")}
        </small>
      </div>
      <ModelAction model={model} actions={actions} />
    </div>
  );
}

function DefaultMode({ book, t }: { book: Notebook; t: T }) {
  const [chosen, setChosen] = useState(() => defaultSearchMode(book));

  return (
    <div className="semanticmode">
      <span>{t("searchDefault")}</span>
      <div
        className="segmented wide"
        role="radiogroup"
        aria-label={t("searchDefault")}
      >
        {SEARCH_MODES.map((mode) => (
          <button
            key={mode}
            role="radio"
            aria-checked={chosen === mode}
            onClick={() => {
              setDefaultSearchMode(book, mode);
              setChosen(mode);
            }}
          >
            {t(modeWord(mode))}
          </button>
        ))}
      </div>
      <p className="settinghint">{t("searchDefaultHint")}</p>
    </div>
  );
}

function EnabledParts({
  controls,
  actions,
}: {
  controls: Controls;
  actions: ModelActions;
}) {
  const { book, status, model, t } = controls;

  return (
    <>
      {model && <SearchModel model={model} actions={actions} />}
      {status.installed && <IndexStatus controls={controls} />}
      <DefaultMode book={book} t={t} />
    </>
  );
}

export function SemanticSettings({
  book,
  ask,
  t,
}: {
  book: Notebook;
  ask: Ask;
  t: T;
}) {
  const semantic = useSemanticStatus(book.id);
  const models = useLocalModels(isSearchModel);
  const { status } = semantic;

  if (semantic.loading) return <LoadingLine t={t} />;
  if (!status) return null;
  if (!status.supported)
    return <p className="muted">{t("semanticUnsupported")}</p>;

  const refresh = async () => {
    await Promise.all([semantic.refresh(), models.refresh()]);
  };
  const model = models.models.find((entry) => entry.id === SEARCH_MODEL_ID);
  const fail = models.setFailure;
  const controls = { book, status, model, ask, t, fail, refresh };
  const actions = { t, ask, refresh, fail };

  return (
    <div className="aisettings semanticsettings">
      <SwitchItem
        label={t("semanticEnabled")}
        pressed={status.enabled}
        toggle={() => void toggle(controls)}
      />
      <p className="settinghint">{t("semanticHint")}</p>
      {status.enabled && <EnabledParts controls={controls} actions={actions} />}
      {models.failure && <p role="alert">{failureText(models.failure, t)}</p>}
    </div>
  );
}

export function SemanticEntry({
  book,
  t,
  open,
}: {
  book: Notebook;
  t: T;
  open: () => void;
}) {
  const { status, loading } = useSemanticStatus(book.id);

  if (!loading && !status?.supported) return null;

  return (
    <button onClick={open}>
      <ScanSearch />
      {t("semanticSearch")}
      <span className={"syncbadge " + (status?.phase ?? "")}>
        {status ? semanticLabel(status, t) : t("loading")}
      </span>
      <ChevronRight className="trail" />
    </button>
  );
}
