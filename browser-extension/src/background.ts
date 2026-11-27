import { hostPermission } from "./providers.js";
import { checkedSnapshot, identifyProvider, permitsFrame, type Grant } from "./session-policy.js";

const host = "com.localmemory.mnemo";
const key = (id: number) => `capture:${id}`;
type Reply = { ok: boolean; code?: string; generation?: number };
type Incoming = { operation?: string; tabId?: number; nonce?: string; snapshot?: unknown };

async function native(request: object): Promise<Reply> {
  try {
    const reply: unknown = await chrome.runtime.sendNativeMessage(host, request);
    if (!reply || typeof reply !== "object" || !("ok" in reply)) return { ok: false };
    return reply as Reply;
  } catch {
    return { ok: false, code: "app_unavailable" };
  }
}

async function begin(tabId: number): Promise<Reply> {
  const tab = await chrome.tabs.get(tabId);
  if (!tab.active || tab.incognito || !tab.url) return { ok: false, code: "invalid_tab" };
  const provider = identifyProvider(tab.url);
  if (!provider || !(await chrome.permissions.contains(hostPermission(provider)))) {
    return { ok: false, code: "site_permission_needed" };
  }
  const policy = await native({ operation: "policy", provider });
  if (!policy.ok || policy.generation === undefined || !Number.isSafeInteger(policy.generation)) return policy;
  const grant: Grant = {
    tabId, provider, url: tab.url, nonce: crypto.randomUUID(), generation: policy.generation,
  };
  await chrome.storage.session.set({ [key(tabId)]: grant });
  try {
    await chrome.scripting.executeScript({
      target: { tabId },
      func: async (entry: string, grant: Grant) => {
        const module = await import(entry);
        module.start(grant);
      },
      args: [chrome.runtime.getURL("content.js"), grant],
    });
    return { ok: true };
  } catch {
    await chrome.storage.session.remove(key(tabId));
    return { ok: false, code: "unable_to_start" };
  }
}

async function dispatch(message: Incoming, sender: chrome.runtime.MessageSender): Promise<Reply> {
  if (!message || typeof message !== "object" || sender.id !== chrome.runtime.id) return { ok: false };
  if (sender.url === chrome.runtime.getURL("popup.html") && sender.tab === undefined) {
    if (!Number.isSafeInteger(message.tabId) || message.tabId === undefined) return { ok: false };
    if (message.operation === "begin") return begin(message.tabId);
    if (message.operation === "stop") {
      await chrome.storage.session.remove(key(message.tabId));
      return { ok: true };
    }
    if (message.operation === "state") {
      const entry = await chrome.storage.session.get(key(message.tabId));
      return { ok: !!entry[key(message.tabId)] };
    }
  }
  const id = sender.tab?.id;
  if (id === undefined) return { ok: false };
  const grant = (await chrome.storage.session.get(key(id)))[key(id)] as Grant | undefined;
  if (!grant || !permitsFrame(grant, message.nonce, sender, await chrome.tabs.get(id), chrome.runtime.id) ||
      !(await chrome.permissions.contains(hostPermission(grant.provider)))) {
    return { ok: false, code: "not_approved" };
  }
  if (message.operation === "authorize") {
    const policy = await native({ operation: "policy", provider: grant.provider });
    const current = policy.ok && policy.generation === grant.generation;
    if (!current) await chrome.storage.session.remove(key(id));
    return { ok: current };
  }
  if (message.operation === "snapshot") {
    const snapshot = checkedSnapshot(message.snapshot, grant);
    if (!snapshot) return { ok: false, code: "invalid_request" };
    return native({ operation: "capture", generation: grant.generation, snapshot });
  }
  return { ok: false };
}

chrome.runtime.onMessage.addListener((message: Incoming, sender, respond) => {
  dispatch(message, sender).then(respond, () => respond({ ok: false, code: "unavailable" }));
  return true;
});
chrome.tabs.onRemoved.addListener((id) => { void chrome.storage.session.remove(key(id)); });
chrome.tabs.onUpdated.addListener((id, change) => {
  if (change.url !== undefined || change.status === "loading") void chrome.storage.session.remove(key(id));
});
