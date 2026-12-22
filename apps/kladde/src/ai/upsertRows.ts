import type { Entry } from "../notebook/notebook";
import { fields } from "../database/fields";
import { validValue } from "../database/validValue";
import { type Field } from "../database/types";
import { applyAutomations, automations } from "../database/rules";
import { splitList, type ComputeScope } from "../database/compute";
import { sharedScope } from "../database/sharedRows";
import { listArg, objectArg, textArg, type ToolArgs } from "./toolArguments";
import type { AgentRun } from "./AgentRun";
import type { ExistingWrite } from "./writeTools";

const NAME_LENGTH = 200;

function propertyOf(database: Entry, key: string): Field {
  const field =
    fields(database).get(key) ??
    Array.from(fields(database).values()).find((item) => item.name === key);

  if (!field) throw Error("Unknown property");

  return field;
}

function rawValue(value: unknown) {
  return typeof value === "number" || typeof value === "boolean"
    ? String(value)
    : textArg(value);
}

async function rowEntry(write: ExistingWrite, spec: ToolArgs) {
  const { run, id, entry } = write;

  if (!spec.id) {
    const row = run.create(textArg(spec.title, NAME_LENGTH), "row", id);

    entry.doc.getArray<string>("row_order").push([row.id]);

    return row;
  }

  const page = run.page(textArg(spec.id));

  if (page?.parent !== id || page.kind !== "row") throw Error("Foreign row");

  return run.entry(textArg(spec.id), true);
}

function writableRelation(run: AgentRun, next: string, stored: string) {
  const linked = splitList(next);

  if (linked.some((id) => run.excluded(id))) throw Error("Invalid relation");
  const unseen = splitList(stored).filter(
    (id) => run.excluded(id) && run.book.pages.has(id),
  );

  return [...linked, ...unseen].join(",");
}

function setValues(write: ExistingWrite, row: Entry, values: ToolArgs) {
  const { run, entry } = write;
  const changed = new Set<string>();

  for (const [key, value] of Object.entries(values)) {
    const field = propertyOf(entry, key);
    const props = row.doc.getMap<string>("properties");
    const valid = validValue(field, rawValue(value), run.book);
    const next =
      field.type === "relation"
        ? writableRelation(run, valid, props.get(field.id) ?? "")
        : valid;

    if (props.get(field.id) !== next) {
      changed.add(field.id);
      props.set(field.id, next);
    }
  }

  return changed;
}

function automationScope({ run, entry }: ExistingWrite) {
  if (!automations(entry).size) return undefined;
  const schema = Array.from(fields(entry).values());

  return sharedScope(run.book, schema, run.exclusions());
}

async function upsertRow(
  write: ExistingWrite,
  value: unknown,
  scope: ComputeScope | undefined,
) {
  const { run, entry, outcome } = write;
  const spec = objectArg(value);
  const row = await rowEntry(write, spec);
  const draft = run.changes.get(row.id)!;

  outcome.rows.push(row.id);
  draft.applied = false;
  if (spec.title) draft.page.title = textArg(spec.title, NAME_LENGTH);
  const changed = setValues(write, row, objectArg(spec.values ?? {}));

  if (!spec.id || changed.size)
    applyAutomations(
      run.book,
      entry,
      row,
      draft.page.title,
      spec.id ? "change" : "create",
      changed,
      undefined,
      run.exclusions(),
      scope,
    );
}

export async function upsertRows(write: ExistingWrite) {
  const scope = await automationScope(write);

  for (const value of listArg(write.args.rows))
    await upsertRow(write, value, scope);
}
