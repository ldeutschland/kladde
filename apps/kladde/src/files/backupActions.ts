import type { T } from "../locale/locale";
import { command } from "../platform/native";
import type { Ask } from "../ui/dialog";
import { restoreBackup } from "./backup";

export const BACKUP_SUFFIX = ".kladde";
const ALREADY_HERE = "Notebook was modified";

export interface BackupTask {
  work: (task: () => Promise<void>) => Promise<void>;
  setMessage: (text: string) => void;
}

export interface BackupSource {
  id: string;
  flush: () => Promise<void>;
}

interface BackupOptions {
  task: BackupTask;
  t: T;
  ask: Ask;
}

function readable(error: unknown, t: T) {
  return String(error).includes(ALREADY_HERE)
    ? Error(t("restoreAlreadyHere"))
    : error;
}

export function backupActions({ task, t, ask }: BackupOptions) {
  async function backup(source: BackupSource, name: string) {
    const password = await ask(t("backup"), "", {
      secret: true,
      placeholder: t("password") + " (≥12)",
      action: t("save"),
    });

    if (!password) return;
    await task.work(async () => {
      await source.flush();
      const saved = await command<string>("export_backup", {
        space: source.id,
        password,
        name,
      });

      task.setMessage(t("backupSaved").replace("{name}", saved));
    });
  }

  async function restore(list: File[]) {
    const file = list[0];

    if (!file.name.toLowerCase().endsWith(BACKUP_SUFFIX)) {
      task.setMessage(t("restoreWrongFile"));

      return;
    }

    const password = await ask(t("password"), "", {
      secret: true,
      action: t("restore"),
    });

    if (!password) return;
    await task.work(async () => {
      try {
        await restoreBackup(file, password, (done) =>
          task.setMessage(Math.round(done * 100) + " %"),
        );
      } catch (error) {
        throw readable(error, t);
      }

      location.reload();
    });
  }

  return { backup, restore };
}
