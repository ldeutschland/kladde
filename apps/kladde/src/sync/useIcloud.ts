import { useEffect, useState } from "react";
import { command } from "../platform/native";
import type {
  AccountInfo,
  RecoveryPhrase,
  SyncPanelProps,
} from "./accountTypes";
import { readableError } from "./accountTypes";
import type { SyncAccount } from "./useSyncAccount";
import type { AccountManagement } from "./useAccountManagement";

export type IcloudAccount =
  "available" | "none" | "restricted" | "unavailable" | "unknown";
export type IcloudAction = "create" | "join" | "recover";

export interface IcloudState {
  offered: boolean;
  account: IcloudAccount;
  exists: boolean | null;
}

const UNOFFERED: IcloudState = {
  offered: false,
  account: "unknown",
  exists: null,
};

export function icloudStatus(deep: boolean) {
  return command<IcloudState>("icloud_status", { deep }).catch(() => UNOFFERED);
}

function icloudInput(form: HTMLFormElement, action: IcloudAction) {
  const data = new FormData(form);

  return {
    action,
    password: data.get("password"),
    recovery: data.get("recovery"),
    confirm: [data.get("first") ?? "", data.get("second") ?? ""],
  };
}

function clearSecrets(form: HTMLFormElement) {
  for (const name of ["password", "recovery"]) {
    const field = form.elements.namedItem(name);

    if (field instanceof HTMLInputElement) field.value = "";
  }
}

export function useIcloud(
  props: SyncPanelProps,
  account: SyncAccount,
  management: AccountManagement,
) {
  const [state, setState] = useState<IcloudState | null>(null);
  const [action, setAction] = useState<IcloudAction>("join");

  async function refresh() {
    const next = await icloudStatus(true);

    setState(next);
    setAction(next.exists === false ? "create" : "join");
  }

  useEffect(() => {
    void refresh();
  }, []);

  async function signIn(input: ReturnType<typeof icloudInput>) {
    const space = await command<string>("icloud_connect", {
      space: props.book.id,
      input,
    });

    account.setPhrase(null);
    management.clearDevices();
    account.setInfo(await command<AccountInfo | null>("account_info"));
    if (!(await command("account_info", { space }))) return;
    await account.syncInto(space);
    if (space !== props.book.id) await props.changeBook(space);
  }

  async function connect() {
    const form = account.form.current;

    if (!form) return;
    account.fail("");

    if (action === "create" && !account.phrase) {
      account.setPhrase(await command<RecoveryPhrase>("phrase"));

      return;
    }

    const input = icloudInput(form, action);

    clearSecrets(form);
    account.setBusy(true);

    try {
      await signIn(input);
    } catch (problem) {
      account.fail(readableError(problem, props.t));
      account.setPhrase(null);
    } finally {
      account.setBusy(false);
    }
  }

  function choose(next: IcloudAction) {
    setAction(next);
    account.setPhrase(null);
    account.fail("");
  }

  return { state, action, choose, connect, refresh };
}

export type Icloud = ReturnType<typeof useIcloud>;
