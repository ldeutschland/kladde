import {
  offersWebSearch,
  onDevice,
  providerOf,
  type Policy,
  type Provider,
} from "../ai/assistant";
import { localOffered, type LocalStatus } from "../ai/localModel";
import type { Ask } from "../ui/dialog";
import type { T, Word } from "../locale/locale";

const DIRECT_PROVIDER_NAMES: Record<
  Exclude<Provider, "local" | "openrouter">,
  Word
> = {
  anthropic: "anthropicName",
  openai: "openaiName",
  compatible: "serverName",
};

function privacyDetail(provider: Provider, t: T) {
  if (provider === "local") return t("aiLocalPrivacyDetail");
  if (provider === "openrouter") return t("aiPrivacyDetail");

  return t("aiDirectPrivacyDetail").replace(
    "{provider}",
    t(DIRECT_PROVIDER_NAMES[provider]),
  );
}

function preferredProvider(
  policy: Policy,
  local: LocalStatus | null,
): Provider {
  const fresh = onDevice(policy) || !policy.model;

  return localOffered(local) && fresh ? "local" : providerOf(policy);
}

export async function enabledPolicy(
  policy: Policy,
  local: LocalStatus | null,
  ask: Ask,
  t: T,
): Promise<Policy | null> {
  const provider = preferredProvider(policy, local);
  const agreed = await ask(t("aiPrivacy"), undefined, {
    detail: privacyDetail(provider, t),
    action: t("aiEnable"),
  });

  if (!agreed) return null;

  const web_search = offersWebSearch(provider) && policy.web_search;

  return { ...policy, enabled: true, provider, web_search };
}

export function providerAllowed(provider: Provider, ask: Ask, t: T) {
  return ask(t("aiCloudSwitch"), undefined, {
    detail: privacyDetail(provider, t),
    action: t("allow"),
  });
}
