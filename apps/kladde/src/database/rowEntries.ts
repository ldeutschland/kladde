import {
  AUTOMATION_ORIGIN,
  type Entry,
  type Notebook,
} from "../notebook/notebook";
import type * as Y from "yjs";
import { splitList } from "./compute";
import { fields, groupFieldId, views } from "./fields";
import {
  automations,
  type ActionKind,
  type Automation,
  type AutomationStep,
} from "./rules";
import type { Field, Rule, View } from "./types";

const OPTION_ACTIONS: ActionKind[] = ["set", "addOption", "removeOption"];

export async function rowEntries(book: Notebook, db: Entry) {
  const pages = Array.from(book.pages.values()).filter(
    (p) => p.parent === db.id && p.kind === "row" && !p.archived,
  );
  const entries: Entry[] = [];

  for (const page of pages) entries.push(await book.load(page.id));

  return entries;
}

type Rename = (value: string) => string;

function renaming(from: string, to: string): Rename {
  return (value) => {
    const chosen = splitList(value);

    return chosen.includes(from)
      ? chosen.map((option) => (option === from ? to : option)).join(",")
      : value;
  };
}

function renamedRules<Rules extends { filters: Rule[] }>(
  rules: Rules,
  fieldId: string,
  rename: Rename,
): Rules {
  return {
    ...rules,
    filters: rules.filters.map((rule) =>
      rule.field === fieldId ? { ...rule, value: rename(rule.value) } : rule,
    ),
  };
}

function renamedView(
  view: View,
  schema: Field[],
  fieldId: string,
  rename: Rename,
): View {
  const { groups, tints, columns } = view;
  const inside = <Rules extends { filters: Rule[] }>(list: Rules[]) =>
    list.map((rules) => renamedRules(rules, fieldId, rename));

  return {
    ...renamedRules(view, fieldId, rename),
    ...(groups && { groups: inside(groups) }),
    ...(tints && { tints: inside(tints) }),
    ...(columns &&
      groupFieldId(view, schema) === fieldId && {
        columns: columns.map(rename),
      }),
  };
}

function renamedAutomation(
  rule: Automation,
  fieldId: string,
  rename: Rename,
): Automation {
  const step = <Step extends AutomationStep>(one: Step): Step =>
    one.field === fieldId && OPTION_ACTIONS.includes(one.action)
      ? { ...one, value: rename(one.value) }
      : one;

  return {
    ...step(renamedRules(rule, fieldId, rename)),
    ...(rule.actions && { actions: rule.actions.map(step) }),
  };
}

function replaceChanged<Value>(
  map: Y.Map<Value>,
  replaced: (value: Value) => Value,
) {
  for (const [id, value] of [...map.entries()]) {
    const next = replaced(value);

    if (JSON.stringify(next) !== JSON.stringify(value)) map.set(id, next);
  }
}

function renameInDatabase(db: Entry, fieldId: string, rename: Rename) {
  const schema = Array.from(fields(db).values());

  db.doc.transact(() => {
    replaceChanged(views(db), (view) =>
      renamedView(view, schema, fieldId, rename),
    );
    replaceChanged(automations(db), (rule) =>
      renamedAutomation(rule, fieldId, rename),
    );
  });
}

export async function renameOption(
  book: Notebook,
  db: Entry,
  fieldId: string,
  from: string,
  to: string,
) {
  const rename = renaming(from, to);

  renameInDatabase(db, fieldId, rename);

  for (const entry of await rowEntries(book, db)) {
    const props = entry.doc.getMap<string>("properties");
    const stored = props.get(fieldId) ?? "";
    const renamed = rename(stored);

    if (renamed === stored) continue;
    entry.doc.transact(() => props.set(fieldId, renamed), AUTOMATION_ORIGIN);
  }

  await book.flush();
}
