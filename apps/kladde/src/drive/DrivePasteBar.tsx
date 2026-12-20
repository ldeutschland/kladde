import { X } from "lucide-react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { canPaste, copiedItems } from "./copying";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { useCopied } from "./driveClipboard";

interface PasteBarProps {
  drive: Notebook;
  folder: string | null;
  actions: DriveActions;
  t: T;
}

function copiedLabel(items: DriveItem[], t: T) {
  if (items.length === 1) return items[0].name;

  return t("driveItemCount").replace("{count}", String(items.length));
}

export function DrivePasteBar({ drive, folder, actions, t }: PasteBarProps) {
  const ids = useCopied(drive.id);
  const items = copiedItems(drive, ids);

  if (!items.length) return null;
  const what = copiedLabel(items, t);

  return (
    <div
      className="drivepastebar"
      role="toolbar"
      aria-label={t("driveCopied") + ": " + what}
    >
      <p>
        <small>{t("driveCopied")}</small>
        <strong>{what}</strong>
      </p>
      <button
        className="drivepastehere"
        disabled={!canPaste(drive, ids, folder)}
        onClick={() => actions.paste(folder, false)}
      >
        {t("drivePasteHere")}
      </button>
      <button
        className="drivepastestop"
        aria-label={t("cancel")}
        title={t("cancel")}
        onClick={actions.stopCopying}
      >
        <X />
      </button>
    </div>
  );
}
