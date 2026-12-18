import { ArchiveRestore, LoaderCircle, ShieldCheck } from "lucide-react";
import { backupActions } from "../files/backupActions";
import { useTransferTask } from "../files/useTransfer";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { ActionRow, FileAction } from "../ui/ActionRow";
import type { Ask } from "../ui/dialog";

const DRIVE_BACKUP_NAME = "Kladde-Drive.kladde";

interface BackupProps {
  drive: Notebook | null;
  ask: Ask;
  t: T;
}

export function DriveBackupSettings({ drive, ask, t }: BackupProps) {
  const task = useTransferTask();
  const { backup, restore } = backupActions({ task, t, ask });

  return (
    <>
      <h3>{t("backup")}</h3>
      {drive && (
        <ActionRow
          icon={ShieldCheck}
          label={t("backup")}
          hint={t("driveBackupHint")}
          disabled={task.busy}
          run={() => void backup(drive, DRIVE_BACKUP_NAME)}
        />
      )}
      <FileAction
        icon={ArchiveRestore}
        label={t("restoreBackup")}
        hint={t("driveRestoreHint")}
        disabled={task.busy}
        pick={(list) => void restore(list)}
      />
      {task.message && (
        <p className="transferstatus" role="status" aria-live="polite">
          {task.busy && <LoaderCircle className="spin" aria-hidden="true" />}
          {task.message}
        </p>
      )}
    </>
  );
}
