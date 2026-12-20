import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { FILE_ID } from "../files/attachments";
import { checkedStates } from "./fileStates";
import { existingDrive } from "./useDrive";

const ASKED_AT_ONCE = 5_000;

interface Shown {
  doc: string;
  revision: string;
}

function shownFiles(drive: Notebook): Shown[] {
  return [...drive.pages.values()].flatMap((page) =>
    page.kind === "file" && page.revision && FILE_ID.test(page.revision)
      ? [{ doc: page.id, revision: page.revision }]
      : [],
  );
}

async function onlyElsewhere(drive: Notebook, files: Shown[]) {
  const asked = new Set(files.map((file) => file.doc));
  const answer = await command<unknown>("drive_file_states", {
    space: drive.id,
    files,
  });

  return [...checkedStates(answer, asked)]
    .filter(([, state]) => state === "cloud")
    .map(([doc]) => doc);
}

export async function keepLocalFiles() {
  const drive = await existingDrive();

  if (!drive) return 0;
  await drive.pages.whole();
  const files = shownFiles(drive);
  const gone: string[] = [];

  for (let start = 0; start < files.length; start += ASKED_AT_ONCE)
    gone.push(
      ...(await onlyElsewhere(
        drive,
        files.slice(start, start + ASKED_AT_ONCE),
      )),
    );

  if (gone.length) await drive.eraseMany(gone);

  return gone.length;
}
