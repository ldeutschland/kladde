import { treeParent, type Notebook } from "../notebook/notebook";
import { copyRevision, movedName, nameKey, takenNames } from "./copying";
import { driveName, keepVersion } from "./drive";
import { fileState, type FileState, type Revision } from "./revisions";
import { deviceName } from "./versionList";

export function headsOf(state: FileState) {
  return state.revisions.filter((revision) =>
    state.heads.includes(revision.id),
  );
}

export function conflictDay(at: number, lang: string) {
  const month = lang.startsWith("de") ? "numeric" : "short";

  return new Intl.DateTimeFormat(lang, { day: "numeric", month }).format(at);
}

export function conflictName(
  name: string,
  revision: Revision,
  lang: string,
  word: string,
) {
  const dot = name.lastIndexOf(".");
  const [stem, extension] =
    dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
  const label = [word, deviceName(revision.by), conflictDay(revision.at, lang)]
    .filter(Boolean)
    .join(" ");

  return driveName(`${stem} (${label})${extension}`);
}

export async function keepBoth(
  drive: Notebook,
  id: string,
  lang: string,
  word: string,
) {
  const state = fileState(await drive.load(id));
  const page = drive.pages.get(id);
  const winner = state.current;

  if (!page || !winner || state.heads.length < 2) return [];
  const parent = treeParent(drive.pages, page);
  const taken = takenNames(drive, parent);
  const copies = [];

  for (const other of headsOf(state).filter((head) => head !== winner)) {
    const wanted = conflictName(page.title, other, lang, word);
    const name = movedName(wanted, taken, false);

    taken.add(nameKey(name));
    copies.push(await copyRevision(drive, id, other, parent, name));
  }

  await keepVersion(drive, id, winner, state.heads);

  return copies;
}
