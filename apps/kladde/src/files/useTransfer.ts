import { useState } from "react";
import { Notebook } from "../notebook/notebook";
import { copyPages } from "../notebook/copyPages";
import type { T } from "../locale/locale";
import type { Ask } from "../ui/dialog";
import { backupActions } from "./backupActions";
import { download } from "./download";
import { importFiles, skippedText } from "./importFiles";
import { zipNotebook } from "./zipNotebook";

export { BACKUP_SUFFIX } from "./backupActions";

const BACKUP_NAME = "Kladde.kladde";

interface TransferOptions {
  book: Notebook;
  t: T;
  ask: Ask;
  open: (id: string) => void;
}

type TransferTask = ReturnType<typeof useTransferTask>;

function reason(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function useTransferTask() {
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);

  async function work(task: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setMessage("");

    try {
      await task();
    } catch (error) {
      setMessage(reason(error));
    } finally {
      setBusy(false);
    }
  }

  return { message, setMessage, busy, work };
}

function useBookMove({ book, t, ask }: TransferOptions, task: TransferTask) {
  const [target, setTarget] = useState("");
  const [pageId, setPageId] = useState("");

  async function move() {
    if (!target || !pageId) return;
    const confirmed = await ask(t("moveBookQuestion"), undefined, {
      action: t("move"),
    });

    if (!confirmed) return;
    await task.work(async () => {
      const destination = await Notebook.open(target);

      await copyPages(book, destination, pageId, true);
      setPageId("");
      task.setMessage(t("moved"));
    });
  }

  return { target, setTarget, pageId, setPageId, move };
}

export function useTransfer(options: TransferOptions) {
  const { book, t, ask, open } = options;
  const task = useTransferTask();
  const { work, setMessage } = task;
  const bookMove = useBookMove(options, task);

  const importList = (list: File[]) =>
    work(async () => {
      setMessage(t("importBusy"));
      const skipped: string[] = [];
      const first = await importFiles(book, list, null, skipped);

      if (!first) setMessage(t("importUnsupported"));
      else if (skipped.length) setMessage(skippedText(t, skipped));
      else open(first);
    });
  const exportAll = () =>
    work(async () => {
      await download("Kladde.zip", await zipNotebook(book), "application/zip");
      setMessage(t("exported"));
    });

  const { backup: backUp, restore } = backupActions({ task, t, ask });
  const backup = () => backUp(book, BACKUP_NAME);

  return { ...task, ...bookMove, importList, exportAll, backup, restore };
}
