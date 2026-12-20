import { useState } from "react";
import { command } from "../platform/native";
import { readableError, usesIcloud, type SyncPanelProps } from "./accountTypes";
import type { SyncAccount } from "./useSyncAccount";

function eraseQuestion(props: SyncPanelProps, icloud: boolean) {
  const { t } = props;

  return props.ask(
    t(icloud ? "eraseIcloudQuestion" : "eraseAccountQuestion"),
    "",
    {
      detail: t(icloud ? "eraseIcloudDetail" : "eraseAccountDetail"),
      action: t("delete"),
      danger: true,
      secret: true,
      placeholder: t("password"),
    },
  );
}

export function useAccountManagement(
  props: SyncPanelProps,
  account: SyncAccount,
) {
  const { t } = props;
  const [devices, setDevices] = useState<string[]>([]);
  const [signingOut, setSigningOut] = useState(false);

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

  async function eraseAccount() {
    const password = await eraseQuestion(props, usesIcloud(account.info));

    if (!password) return;
    account.setBusy(true);
    account.fail("");

    try {
      await command("device_action", { action: "erase", password });
      await import("../drive/localFiles")
        .then((files) => files.keepLocalFiles())
        .catch(() => 0);
      location.reload();
    } catch (problem) {
      account.fail(readableError(problem, t));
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
    eraseAccount,
    signingOut,
    signOut: () => setSigningOut(true),
    stayIn: () => setSigningOut(false),
  };
}

export type AccountManagement = ReturnType<typeof useAccountManagement>;
