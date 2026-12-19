import { useState } from "react";
import { command } from "../platform/native";
import { SYNC_OFF } from "./sync";
import { readableError, usesIcloud, type SyncPanelProps } from "./accountTypes";
import type { Word } from "../locale/locale";
import type { SyncAccount } from "./useSyncAccount";

type Removal = "disconnect" | "erase";

const REMOVAL_TEXT: Record<
  Removal,
  Record<"relay" | "icloud", [Word, Word]>
> = {
  erase: {
    relay: ["eraseAccountQuestion", "eraseAccountDetail"],
    icloud: ["eraseIcloudQuestion", "eraseIcloudDetail"],
  },
  disconnect: {
    relay: ["disconnectQuestion", "disconnectDetail"],
    icloud: ["disconnectQuestion", "disconnectIcloudDetail"],
  },
};

function removalQuestion(
  props: SyncPanelProps,
  removal: Removal,
  icloud: boolean,
) {
  const { t } = props;
  const erase = removal === "erase";
  const [question, detail] = REMOVAL_TEXT[removal][icloud ? "icloud" : "relay"];

  return props.ask(t(question), erase ? "" : undefined, {
    detail: t(detail),
    action: t(erase ? "delete" : "remove"),
    danger: erase,
    secret: erase,
    placeholder: erase ? t("password") : undefined,
  });
}

export function useAccountManagement(
  props: SyncPanelProps,
  account: SyncAccount,
) {
  const { t } = props;
  const [devices, setDevices] = useState<string[]>([]);

  async function removeDevice() {
    const confirmed = await props.ask(t("revokeQuestion"), undefined, {
      detail: t(
        usesIcloud(account.info) ? "icloudRevokeDetail" : "revokeDetail",
      ),
      action: t("remove"),
      danger: true,
    });

    if (!confirmed) return;
    setDevices([]);
    account.chooseAction("revoke");
  }

  function signedOut() {
    account.setInfo(null);
    account.setAction("login");
    account.setPhrase(null);
    setDevices([]);
    account.form.current?.reset();
    props.setStatus(SYNC_OFF);
  }

  async function removeAccount(removal: Removal) {
    const answer = await removalQuestion(
      props,
      removal,
      usesIcloud(account.info),
    );

    if (!answer) return;
    account.setBusy(true);
    account.fail("");

    try {
      await command(
        "device_action",
        removal === "erase"
          ? { action: removal, password: answer }
          : { action: removal },
      );
      signedOut();
    } catch (problem) {
      account.fail(readableError(problem, t));
    } finally {
      account.setBusy(false);
    }
  }

  return {
    devices,
    clearDevices: () => setDevices([]),
    listDevices: () =>
      account.attempt(async () =>
        setDevices(await command("device_action", { action: "list" })),
      ),
    removeDevice,
    removeAccount,
  };
}

export type AccountManagement = ReturnType<typeof useAccountManagement>;
