import { ArrowUpRight } from "lucide-react";
import { Select } from "../ui/Select";
import { SwitchItem } from "../ui/SwitchItem";
import { memoryAuto, setMemoryAuto } from "../ai/aiPages";
import {
  isProvider,
  onDevice,
  providerOf,
  PROVIDERS,
  viaOpenrouter,
  type Policy,
  type Provider,
} from "../ai/assistant";
import { localOffered, type LocalStatus } from "../ai/localModel";
import type { Notebook } from "../notebook/notebook";
import type { Ask } from "../ui/dialog";
import {
  aiLanguage,
  LANGUAGE_CHOICES,
  setAiLanguage,
  type T,
  type Word,
} from "../locale/locale";
import { LocalModels } from "./LocalModels";
import { effectiveMode, modeChoices } from "./modes";
import { useAiSettings } from "./useAiSettings";

const BUDGET_MAX = 50;
const STEPS_MAX = 100;
const ADDRESS_MAX = 512;
const ADDRESS_EXAMPLE = "http://localhost:11434/v1";

const PROVIDER_LABELS: Record<Provider, Word> = {
  local: "localModel",
  openrouter: "cloudModel",
  anthropic: "anthropicModel",
  openai: "openaiModel",
  compatible: "compatibleModel",
};

const KEY_LABELS: Partial<Record<Provider, Word>> = {
  openrouter: "apiKey",
  anthropic: "anthropicKey",
  openai: "openaiKey",
};

type Settings = ReturnType<typeof useAiSettings>;

interface SectionProps {
  settings: Settings;
  policy: Policy;
  t: T;
}

function validBudget(budget: number) {
  return Number.isFinite(budget) && budget > 0 && budget <= BUDGET_MAX;
}

function validSteps(steps: number) {
  return Number.isInteger(steps) && steps >= 1 && steps <= STEPS_MAX;
}

function KeyField({
  settings,
  label,
  t,
}: {
  settings: Settings;
  label: string;
  t: T;
}) {
  return (
    <label>
      {label}
      <span className="aifield">
        <input
          type="password"
          autoComplete="off"
          spellCheck={false}
          ref={settings.keyField}
        />
        <button>{t("save")}</button>
      </span>
    </label>
  );
}

function KeyForm({ settings, policy, t }: SectionProps) {
  const label = t(KEY_LABELS[providerOf(policy)] ?? "apiKey");

  return (
    <form onSubmit={(event) => void settings.saveKey(event)}>
      <KeyField settings={settings} label={label} t={t} />
    </form>
  );
}

function ServerForm({ settings, t }: Omit<SectionProps, "policy">) {
  return (
    <form onSubmit={(event) => void settings.saveServer(event)}>
      <label>
        {t("serverAddress")}
        <input
          type="url"
          autoComplete="off"
          spellCheck={false}
          maxLength={ADDRESS_MAX}
          placeholder={ADDRESS_EXAMPLE}
          value={settings.address}
          onChange={(event) => settings.setAddress(event.target.value)}
        />
      </label>
      <KeyField settings={settings} label={t("serverKey")} t={t} />
      <p className="settinghint">{t("serverHint")}</p>
    </form>
  );
}

function ModelField({ settings, policy, t }: SectionProps) {
  const choices = [
    { value: "", label: t("choose") },
    ...[...new Set([policy.model, ...settings.models])]
      .filter(Boolean)
      .map((model) => ({ value: model, label: model })),
  ];

  return (
    <label>
      {t("model")}
      <span className="aifield">
        <Select
          label={t("model")}
          searchLabel={t("search")}
          value={policy.model}
          choices={choices}
          change={(model) => void settings.change({ model })}
        />
        <button type="button" onClick={settings.refreshModels}>
          {t("models")}
        </button>
      </span>
    </label>
  );
}

function BudgetField({ settings, policy, t }: SectionProps) {
  return (
    <label>
      {t("limit")}
      <input
        type="number"
        min="0.01"
        max={String(BUDGET_MAX)}
        step="0.01"
        defaultValue={policy.budget}
        onBlur={(event) => {
          const budget = Number(event.target.value);

          if (validBudget(budget)) void settings.change({ budget });
        }}
      />
    </label>
  );
}

function StepField({ settings, policy, t }: SectionProps) {
  return (
    <label>
      {t("stepLimit")}
      <input
        type="number"
        min="1"
        max={String(STEPS_MAX)}
        defaultValue={policy.steps}
        onBlur={(event) => {
          const steps = Number(event.target.value);

          if (validSteps(steps)) void settings.change({ steps });
        }}
      />
    </label>
  );
}

function ProviderField({
  local,
  ...section
}: SectionProps & { local: LocalStatus | null }) {
  const { settings, policy, t } = section;
  const offered = PROVIDERS.filter(
    (provider) =>
      provider !== "local" || onDevice(policy) || localOffered(local),
  );
  const choices = offered.map((provider) => ({
    value: provider,
    label: t(PROVIDER_LABELS[provider]),
  }));

  return (
    <label>
      {t("aiWhere")}
      <Select
        label={t("aiWhere")}
        value={providerOf(policy)}
        choices={choices}
        change={(next) => {
          if (isProvider(next)) void settings.chooseProvider(next);
        }}
      />
    </label>
  );
}

function CloudModel(section: SectionProps) {
  const server = providerOf(section.policy) === "compatible";

  return (
    <>
      {server ? (
        <ServerForm settings={section.settings} t={section.t} />
      ) : (
        <KeyForm {...section} />
      )}
      <ModelField {...section} />
    </>
  );
}

function CloudLimits(section: SectionProps) {
  const { settings, policy, t } = section;

  if (!viaOpenrouter(policy))
    return (
      <>
        <StepField {...section} />
        <p className="settinghint">{t("providerCostHint")}</p>
      </>
    );

  return (
    <>
      <SwitchItem
        label={t("zdr")}
        pressed={policy.zdr}
        toggle={() => void settings.toggleZdr()}
      />
      <BudgetField {...section} />
      <StepField {...section} />
    </>
  );
}

function ModeField({
  book,
  mode,
  policy,
  t,
}: {
  book: Notebook;
  mode: string;
  policy: Policy;
  t: T;
}) {
  return (
    <label>
      {t("mode")}
      <Select
        label={t("mode")}
        value={effectiveMode(mode, policy)}
        choices={modeChoices(t, policy)}
        change={(next) => book.settings.set("agentMode", next)}
      />
    </label>
  );
}

function LanguageField({ book, t }: { book: Notebook; t: T }) {
  const choices = [
    { value: "", label: t("aiLanguageApp") },
    ...LANGUAGE_CHOICES,
  ];

  return (
    <label>
      {t("aiLanguage")}
      <Select
        label={t("aiLanguage")}
        value={aiLanguage(book)}
        choices={choices}
        change={(next) => setAiLanguage(book, next)}
      />
    </label>
  );
}

function MemorySettings({
  book,
  t,
  openHome,
}: {
  book: Notebook;
  t: T;
  openHome: () => void;
}) {
  return (
    <>
      <SwitchItem
        label={t("aiMemoryAuto")}
        pressed={memoryAuto(book)}
        toggle={() => setMemoryAuto(book, !memoryAuto(book))}
      />
      <p className="settinghint">{t("aiMemoryAutoHint")}</p>
      <button className="settinglink" onClick={openHome}>
        <ArrowUpRight />
        <span className="grow">{t("aiOpenHome")}</span>
      </button>
      <p className="settinghint">{t("aiOpenHomeHint")}</p>
    </>
  );
}

function EnabledSettings({
  book,
  mode,
  openHome,
  local,
  ask,
  ...section
}: SectionProps & {
  book: Notebook;
  mode: string;
  openHome: () => void;
  local: LocalStatus | null;
  ask: Ask;
}) {
  const { policy, settings, t } = section;
  const onPhone = onDevice(policy);

  return (
    <>
      <ProviderField {...section} local={local} />
      {onPhone ? (
        <LocalModels
          policy={policy}
          local={local}
          choose={(model) => void settings.change({ model })}
          ask={ask}
          t={t}
        />
      ) : (
        <CloudModel {...section} />
      )}
      {onPhone && <LanguageField book={book} t={t} />}
      <ModeField book={book} mode={mode} policy={policy} t={t} />
      {onPhone && <p className="settinghint">{t("localDrafts")}</p>}
      <MemorySettings book={book} t={t} openHome={openHome} />
      {!onPhone && <CloudLimits {...section} />}
    </>
  );
}

function introWord(policy: Policy, local: LocalStatus | null) {
  const prefersDevice = policy.enabled ? onDevice(policy) : localOffered(local);

  return prefersDevice ? "aiIntroLocal" : "aiIntro";
}

export function AiSettings({
  book,
  policy,
  setPolicy,
  local,
  mode,
  ask,
  t,
  openHome,
}: {
  book: Notebook;
  policy: Policy;
  setPolicy: (policy: Policy) => void;
  local: LocalStatus | null;
  mode: string;
  ask: Ask;
  t: T;
  openHome: () => void;
}) {
  const settings = useAiSettings({ book, policy, setPolicy, local, ask, t });

  return (
    <div className="aisettings">
      <SwitchItem
        label={t("enabled")}
        pressed={policy.enabled}
        toggle={() => void settings.toggleEnabled()}
      />
      {policy.enabled && (
        <EnabledSettings
          book={book}
          mode={mode}
          openHome={openHome}
          local={local}
          ask={ask}
          settings={settings}
          policy={policy}
          t={t}
        />
      )}
      <p className="muted">{t(introWord(policy, local))}</p>
      {settings.note && <p role="status">{settings.note}</p>}
    </div>
  );
}
