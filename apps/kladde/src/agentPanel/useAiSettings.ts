import { useEffect, useRef, useState, type FormEvent } from "react";
import { command } from "../platform/native";
import {
  loadModels,
  providerOf,
  savePolicy,
  type Policy,
  type Provider,
} from "../ai/assistant";
import type { LocalStatus } from "../ai/localModel";
import type { Notebook } from "../notebook/notebook";
import type { Ask } from "../ui/dialog";
import type { T } from "../locale/locale";
import { enabledPolicy, providerAllowed } from "./aiConsent";

interface SettingsOptions {
  book: Notebook;
  policy: Policy;
  setPolicy: (policy: Policy) => void;
  local: LocalStatus | null;
  ask: Ask;
  t: T;
}

export function useAiSettings({
  book,
  policy,
  setPolicy,
  local,
  ask,
  t,
}: SettingsOptions) {
  const [models, setModels] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const [address, setAddress] = useState("");
  const keyField = useRef<HTMLInputElement>(null);
  const provider = providerOf(policy);

  useEffect(() => {
    if (provider !== "compatible") return;
    command<string | null>("ai_server_address")
      .then((saved) => setAddress(saved ?? ""))
      .catch(() => {});
  }, [provider]);

  async function change(patch: Partial<Policy>) {
    const next = { ...policy, ...patch };

    try {
      await savePolicy(book.id, next);
      setPolicy(next);
      setNote("");
    } catch (error) {
      setNote(String(error));
    }
  }

  async function refreshModels() {
    try {
      setModels(await loadModels(book.id));
      setNote("");
    } catch (error) {
      setNote(String(error));
    }
  }

  async function saveKey(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const field = keyField.current;
    const value = field?.value.trim() ?? "";

    if (!field || !value) return;
    field.value = "";

    try {
      await command("ai_key", { provider, key: value });
      setNote(t("keySaved"));
      await refreshModels();
    } catch (error) {
      setNote(String(error));
    }
  }

  async function saveServer(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const field = keyField.current;
    const server = address.trim();

    if (!field || !server) return;
    const key = field.value.trim();

    field.value = "";

    try {
      await command("ai_server", { address: server, key });
      setNote(t("serverSaved"));
      await refreshModels();
    } catch (error) {
      setNote(String(error));
    }
  }

  async function toggleEnabled() {
    if (policy.enabled) return change({ enabled: false });
    const next = await enabledPolicy(policy, local, ask, t);

    if (next) await change(next);
  }

  async function chooseProvider(next: Provider) {
    if (next === provider) return;
    if (next !== "local" && !(await providerAllowed(next, ask, t))) return;
    setModels([]);
    await change({ provider: next, web_search: false, model: "" });
  }

  async function toggleZdr() {
    if (
      !policy.zdr ||
      (await ask(t("zdrWarn"), undefined, {
        detail: t("zdrDetail"),
        action: t("allow"),
      }))
    )
      await change({ zdr: !policy.zdr });
  }

  return {
    models,
    note,
    keyField,
    address,
    setAddress,
    change,
    refreshModels,
    saveKey,
    saveServer,
    toggleEnabled,
    chooseProvider,
    toggleZdr,
  };
}
