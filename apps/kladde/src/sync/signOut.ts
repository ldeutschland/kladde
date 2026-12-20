import { FILE_ID } from "../files/attachments";
import type { T } from "../locale/locale";
import { command } from "../platform/native";

export type Keep = "notebooks" | "nothing";

export interface AccountSpace {
  id: string;
  title: string;
  drive: boolean;
  changes: number;
  files: number;
}

export interface Leaving {
  spaces: AccountSpace[];
  others: number;
}

const MAX_SPACES = 4096;

function count(value: unknown) {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0
    ? value
    : null;
}

function checkedSpace(value: unknown): AccountSpace | null {
  if (!value || typeof value !== "object") return null;
  const { id, title, drive, changes, files } = value as Record<string, unknown>;
  const changed = count(changes);
  const waiting = count(files);

  if (typeof id !== "string" || !FILE_ID.test(id)) return null;
  if (typeof title !== "string" || typeof drive !== "boolean") return null;
  if (changed === null || waiting === null) return null;

  return { id, title, drive, changes: changed, files: waiting };
}

export function checkedLeaving(value: unknown): Leaving | null {
  if (!value || typeof value !== "object") return null;
  const { spaces, others } = value as Record<string, unknown>;
  const kept = count(others);

  if (!Array.isArray(spaces) || spaces.length > MAX_SPACES || kept === null)
    return null;
  const checked = spaces.map(checkedSpace);

  if (checked.some((space) => space === null)) return null;

  return { spaces: checked as AccountSpace[], others: kept };
}

export function removedBy(leaving: Leaving, keep: Keep) {
  return leaving.spaces.filter((space) => keep === "nothing" || space.drive);
}

export function unsentIn(spaces: AccountSpace[]) {
  return spaces.filter((space) => space.changes > 0 || space.files > 0);
}

export function unsentLine(space: AccountSpace, t: T) {
  const name = space.drive ? t("drive") : space.title || t("untitled");
  const counts = [
    [
      space.changes,
      t(space.changes === 1 ? "signOutChange" : "signOutChanges"),
    ],
    [space.files, t(space.files === 1 ? "signOutFile" : "signOutFiles")],
  ] as const;
  const shown = counts
    .filter(([amount]) => amount > 0)
    .map(([amount, word]) => word.replace("{n}", String(amount)));

  return name + ": " + shown.join(", ");
}

export async function accountLeaving() {
  return checkedLeaving(await command<unknown>("sign_out_check"));
}

export async function signOut(keep: Keep) {
  await command("sign_out", { keep });
  location.reload();
}
