import { selectedRoute, type Snapshot } from "./capture.js";
import { providers, type Provider } from "./providers.js";

export type Grant = {
  tabId: number;
  provider: Provider;
  url: string;
  nonce: string;
  generation: number;
};

export function identifyProvider(url: string): Provider | undefined {
  return (Object.keys(providers) as Provider[]).find((provider) => selectedRoute(provider, url));
}

export function permitsFrame(
  grant: Grant, nonce: unknown, sender: chrome.runtime.MessageSender,
  tab: chrome.tabs.Tab | undefined, extensionID: string
): boolean {
  return nonce === grant.nonce && sender.id === extensionID && sender.frameId === 0 &&
    sender.origin === providers[grant.provider].origin && sender.url === grant.url &&
    sender.tab?.id === grant.tabId && sender.tab.incognito === false &&
    tab?.id === grant.tabId && tab.active && tab.incognito === false && tab.url === grant.url;
}

export function checkedSnapshot(raw: unknown, grant: Grant): Snapshot | undefined {
  if (!raw || typeof raw !== "object") return;
  const item = raw as Partial<Snapshot>;
  const route = selectedRoute(grant.provider, grant.url);
  if (!route || item.schema_version !== 1 || item.provider !== grant.provider ||
      item.source_kind !== "browser" || item.source_key !== route.id ||
      item.session_key !== grant.nonce || item.source_url !== route.url ||
      !Number.isSafeInteger(item.observed_at) || !Array.isArray(item.messages) ||
      !item.messages.length || item.messages.length > 1_000) return;
  const keys = new Set<string>();
  let textUnits = 0;
  const messages: Snapshot["messages"] = [];
  for (const turn of item.messages) {
    if (!turn || (turn.role !== "user" && turn.role !== "assistant") ||
        (turn.status !== "streaming" && turn.status !== "final") ||
        typeof turn.source_message_key !== "string" || !/^[a-zA-Z0-9_-]{1,256}$/.test(turn.source_message_key) ||
        keys.has(turn.source_message_key) || typeof turn.text !== "string" || !turn.text.trim() || turn.text.includes("\0")) return;
    textUnits += turn.text.length;
    if (textUnits > 2_000_000) return;
    keys.add(turn.source_message_key);
    messages.push({ role: turn.role, source_message_key: turn.source_message_key, text: turn.text, status: turn.status });
  }

  return {
    schema_version: 1, provider: grant.provider, source_kind: "browser",
    source_key: route.id, session_key: grant.nonce, source_url: route.url,
    observed_at: item.observed_at ?? 0, completeness: "partial", messages,
  };
}
