import type { RefObject } from "react";
import {
  ArrowUp,
  AtSign,
  Check,
  EyeOff,
  FileText,
  Globe,
  LayoutTemplate,
  Plus,
  Settings,
  Square,
  X,
} from "lucide-react";
import type { Notebook, Page } from "../notebook/notebook";
import type { T, Word } from "../locale/locale";
import {
  offersWebSearch,
  providerOf,
  type Policy,
  type Provider,
} from "../ai/assistant";
import type { AiRole } from "../ai/aiPages";
import { ATTACHED_PAGES } from "../ai/AgentRun";
import { Popover, listKeys } from "../ui/dialog";
import { Select } from "../ui/Select";
import { effectiveMode, modeChoices } from "./modes";

const QUESTION_LENGTH = 8192;

export interface ComposerProps {
  book: Notebook;
  t: T;
  policy: Policy;
  mode: string;
  busy: boolean;
  draft: string;
  input: RefObject<HTMLTextAreaElement | null>;
  typeDraft: (field: HTMLTextAreaElement) => void;
  submit: () => void;
  stop: () => void;
  template: Page | undefined;
  clearTemplate: () => void;
  templates: Page[];
  templateMenu: DOMRect | null;
  setTemplateMenu: (anchor: DOMRect | null) => void;
  applyTemplate: (id: string) => void;
  showLibrary: (tab: AiRole) => void;
  openExcluded: boolean;
  pageContext: Page | undefined;
  attached: string[];
  detach: (id: string) => void;
  attachPage: (id: string) => void;
  picking: boolean;
  setPicking: (picking: boolean) => void;
  closePicker: () => void;
  pickQuery: string;
  setPickQuery: (query: string) => void;
  pickable: Page[];
  webSaving: boolean;
  webError: string;
  webNotice: boolean;
  toggleWeb: () => void;
}

function suggestedPage(c: ComposerProps) {
  const page = c.pageContext;

  return page && !c.attached.includes(page.id) ? page : undefined;
}

function hasContext(c: ComposerProps) {
  return (
    !!c.template ||
    c.openExcluded ||
    c.attached.length > 0 ||
    !!suggestedPage(c)
  );
}

function AttachedChips({ c }: { c: ComposerProps }) {
  const { book, t } = c;

  return (
    <>
      {c.attached.map((id) => (
        <span className="chip" key={id}>
          <FileText />
          <span className="grow">
            {book.pages.get(id)?.title || t("untitled")}
          </span>
          <button
            type="button"
            aria-label={t("remove")}
            onClick={() => c.detach(id)}
          >
            <X />
          </button>
        </span>
      ))}
    </>
  );
}

function TemplateChip({ c, template }: { c: ComposerProps; template: Page }) {
  const { t } = c;

  return (
    <span className="chip agentchip">
      <LayoutTemplate />
      <span className="grow">{template.title || t("untitled")}</span>
      <button
        type="button"
        aria-label={t("remove") + ": " + template.title}
        disabled={c.busy}
        onClick={c.clearTemplate}
      >
        <X />
      </button>
    </span>
  );
}

function SuggestedPageChip({ c, page }: { c: ComposerProps; page: Page }) {
  const { t } = c;

  return (
    <button
      type="button"
      className="chip suggestchip"
      aria-label={t("active")}
      title={t("active")}
      onClick={() => c.attachPage(page.id)}
    >
      <Plus />
      <span className="grow">{page.title || t("untitled")}</span>
    </button>
  );
}

function ContextChips({ c }: { c: ComposerProps }) {
  const { t, template } = c;
  const suggested = suggestedPage(c);

  if (!hasContext(c)) return null;

  return (
    <div className="aicontext">
      {template && <TemplateChip c={c} template={template} />}
      {c.openExcluded && (
        <span className="chip excludedchip" title={t("aiExcludedPage")}>
          <EyeOff />
          {t("aiExcludedChip")}
        </span>
      )}
      <AttachedChips c={c} />
      {suggested && <SuggestedPageChip c={c} page={suggested} />}
    </div>
  );
}

function TemplateMenu({ c, anchor }: { c: ComposerProps; anchor: DOMRect }) {
  const { t, templates } = c;

  return (
    <Popover
      anchor={anchor}
      label={t("aiTemplates")}
      close={() => c.setTemplateMenu(null)}
    >
      <div className="menu" role="menu" onKeyDown={listKeys}>
        {templates.map((page, i) => (
          <button
            key={page.id}
            role="menuitem"
            autoFocus={i === 0}
            onClick={() => c.applyTemplate(page.id)}
          >
            <LayoutTemplate />
            <span className="grow">{page.title || t("untitled")}</span>
            {page.id === c.template?.id && <Check />}
          </button>
        ))}
        {!templates.length && <p className="menunote">{t("templateEmpty")}</p>}
        <hr />
        <button
          role="menuitem"
          autoFocus={!templates.length}
          onClick={() => c.showLibrary("template")}
        >
          <Settings />
          {t("templateManage")}
        </button>
      </div>
    </Popover>
  );
}

function PagePicker({ c }: { c: ComposerProps }) {
  const { t, pickable } = c;

  return (
    <div className="aipicker" role="group" aria-label={t("attachPage")}>
      <input
        autoFocus
        value={c.pickQuery}
        maxLength={200}
        placeholder={t("searchPages")}
        aria-label={t("searchPages")}
        onChange={(e) => c.setPickQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            c.closePicker();
          }

          if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
          e.preventDefault();
          if (pickable[0]) c.attachPage(pickable[0].id);
        }}
      />
      {pickable.map((p) => (
        <button type="button" key={p.id} onClick={() => c.attachPage(p.id)}>
          <FileText />
          <span className="grow">{p.title || t("untitled")}</span>
        </button>
      ))}
      {!pickable.length && <small>{t("noResults")}</small>}
    </div>
  );
}

const WEB_NOTICES: Partial<Record<Provider, Word>> = {
  openrouter: "webSearchNotice",
  anthropic: "webSearchNoticeAnthropic",
  openai: "webSearchNoticeOpenai",
};

function webNotice(policy: Policy, t: T) {
  return t(WEB_NOTICES[providerOf(policy)] ?? "webSearchNotice");
}

function WebToggle({ c }: { c: ComposerProps }) {
  const { t, policy } = c;

  return (
    <button
      type="button"
      className="composericon"
      aria-label={t("webSearch")}
      aria-pressed={policy.web_search}
      disabled={c.webSaving}
      onClick={c.toggleWeb}
      title={t("webSearch") + ": " + webNotice(policy, t)}
    >
      <Globe />
    </button>
  );
}

function AttachButton({ c }: { c: ComposerProps }) {
  const { t } = c;

  if (c.attached.length >= ATTACHED_PAGES) return null;

  return (
    <button
      type="button"
      className="composericon"
      aria-label={t("attachPage")}
      title={t("attachPage")}
      aria-expanded={c.picking}
      onClick={() => (c.picking ? c.closePicker() : c.setPicking(true))}
    >
      <AtSign />
    </button>
  );
}

function TemplateButton({ c }: { c: ComposerProps }) {
  const { t } = c;

  return (
    <button
      type="button"
      className="composericon"
      aria-label={t("aiTemplates")}
      title={t("aiTemplates")}
      aria-haspopup="menu"
      aria-expanded={!!c.templateMenu}
      onClick={(e) =>
        c.setTemplateMenu(e.currentTarget.getBoundingClientRect())
      }
    >
      <LayoutTemplate />
    </button>
  );
}

function SendButton({ c }: { c: ComposerProps }) {
  const { t } = c;

  if (c.busy)
    return (
      <button
        type="button"
        className="send"
        aria-label={t("stop")}
        title={t("stop")}
        onClick={c.stop}
      >
        <Square />
      </button>
    );

  return (
    <button
      className="send"
      aria-label={t("send")}
      title={t("send")}
      disabled={!c.draft.trim() || c.webSaving}
    >
      <ArrowUp />
    </button>
  );
}

function ComposerBar({ c }: { c: ComposerProps }) {
  const { book, t, policy } = c;

  return (
    <div className="composerbar">
      <AttachButton c={c} />
      <TemplateButton c={c} />
      {offersWebSearch(providerOf(policy)) && <WebToggle c={c} />}
      <Select
        label={t("mode")}
        value={effectiveMode(c.mode, policy)}
        choices={modeChoices(t, policy)}
        change={(next) => book.settings.set("agentMode", next)}
      />
      <SendButton c={c} />
    </div>
  );
}

export function Composer(c: ComposerProps) {
  const { t } = c;

  return (
    <form
      className="composer"
      onSubmit={(e) => {
        e.preventDefault();
        c.submit();
      }}
    >
      {c.picking && <PagePicker c={c} />}
      <ContextChips c={c} />
      {c.templateMenu && <TemplateMenu c={c} anchor={c.templateMenu} />}
      <textarea
        ref={c.input}
        rows={1}
        autoFocus
        aria-label={t("question")}
        placeholder={t("askAnything")}
        maxLength={QUESTION_LENGTH}
        value={c.draft}
        onChange={(e) => c.typeDraft(e.target)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing)
            return;
          e.preventDefault();
          c.submit();
        }}
      />
      <ComposerBar c={c} />
      {c.webError && <p role="alert">{c.webError}</p>}
      {c.webNotice && c.policy.web_search && (
        <small className="webnotice">{webNotice(c.policy, t)}</small>
      )}
    </form>
  );
}
