import { FILE_ID } from "../files/attachments";
import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { applyRemote } from "../sync/sync";
import { restoredVersion } from "./drive";
import type { Revision } from "./revisions";

export async function restoreVersion(
  drive: Notebook,
  id: string,
  revision: Revision,
) {
  await drive.flush();
  await command("drive_fetch_revision", {
    space: drive.id,
    doc: id,
    revision: revision.id,
  });

  return restoredVersion(drive, id, revision);
}

export async function deleteVersions(
  drive: Notebook,
  id: string,
  revision: string,
) {
  await drive.flush();
  const removed = await command<unknown>("drive_delete_versions", {
    space: drive.id,
    doc: id,
    revision,
  });

  await applyRemote(drive, id);

  return Array.isArray(removed)
    ? removed.filter((one) => typeof one === "string" && FILE_ID.test(one))
    : [];
}
