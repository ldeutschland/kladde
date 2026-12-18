import type { Notebook } from "../notebook/notebook";

export const RETENTION_DAYS = [0, 7, 30, 90, 365] as const;
export const RETENTION_MAX = [5, 10, 20] as const;
export const DEFAULT_RETENTION: Retention = { days: 30, max: 20 };
const SETTING = "retention";

export interface Retention {
  days: number;
  max: number;
}

function oneOf(choices: readonly number[], value: unknown) {
  return typeof value === "number" && choices.includes(value);
}

export function retentionOf(value: unknown): Retention | null {
  if (value === undefined) return DEFAULT_RETENTION;
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const own = (key: string) =>
    Object.hasOwn(value, key)
      ? (value as Record<string, unknown>)[key]
      : undefined;
  const [days, max] = [own("days"), own("max")];

  if (!oneOf(RETENTION_DAYS, days) || !oneOf(RETENTION_MAX, max)) return null;

  return { days: days as number, max: max as number };
}

export function readRetention(drive: Notebook) {
  return retentionOf(drive.settings.get(SETTING));
}

export async function saveRetention(drive: Notebook, retention: Retention) {
  const checked = retentionOf(retention);

  if (!checked) throw Error("Invalid retention");
  drive.settings.set(SETTING, { days: checked.days, max: checked.max });
  await drive.flush();
}
