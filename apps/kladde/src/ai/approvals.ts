import { clippedText } from "../notebook/clippedText";
import type { T, Word } from "../locale/locale";
import type { Ask } from "../ui/dialog";

const QUESTION_LENGTH = 1000;
const NAME_LENGTH = 200;

const WORDS: Record<string, Word> = {
  archive_page: "aiWantsTrash",
  edit_page: "aiWantsDelete",
  update_database_schema: "aiWantsRemoveFields",
  set_automation: "aiWantsAutomation",
  move_page: "aiWantsMove",
};

export interface Approval {
  tool: string;
  title: string;
  count: number;
}

export type AgentAsk = (
  question: string,
  initial?: string,
  approval?: Approval,
) => Promise<string | null>;

export function shortened(name: string) {
  if (name.length <= NAME_LENGTH) return name;

  return clippedText(name, NAME_LENGTH) + "…";
}

function approvalText({ tool, title, count }: Approval, t: T) {
  const values: Record<string, string> = {
    title,
    count: String(count),
  };

  return t(WORDS[tool]).replace(/\{(title|count)\}/g, (_, key) => values[key]);
}

export function askForAi(ask: Ask, t: T): AgentAsk {
  return (question, initial, approval) => {
    if (approval)
      return ask(t("aiWants"), undefined, {
        detail: approvalText(approval, t),
        action: t("allow"),
        danger: true,
      });

    return ask(t("aiAsks"), initial, {
      detail: clippedText(question, QUESTION_LENGTH),
      placeholder: t("aiAsksAnswer"),
      action: t("send"),
    });
  };
}
