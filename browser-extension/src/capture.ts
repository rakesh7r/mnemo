import { providers, type Provider } from "./providers.js";

export type Turn = { source_message_key?: string; role: "user" | "assistant"; text: string };
export type Snapshot = {
  schema_version: 1;
  provider: Provider;
  source_kind: "browser";
  source_key: string;
  session_key: string;
  source_url: string;
  observed_at: number;
  completeness: "partial";
  messages: (Turn & { status: "streaming" | "final" })[];
};

export function selectedRoute(provider: Provider, href: string): { id: string; url: string } | undefined {
  let url: URL;
  try { url = new URL(href); } catch { return undefined; }
  const expected = providers[provider];
  if (url.origin !== expected.origin || url.username || url.password || url.search || url.hash) return;
  const [leading, route, id, ...extra] = url.pathname.split("/");
  if (leading !== "" || route !== expected.route || !id || extra.length || !/^[a-zA-Z0-9_-]{1,128}$/.test(id)) return;
  return { id, url: `${expected.origin}/${expected.route}/${id}` };
}

const excluded = "textarea,input,button,script,style,template,[contenteditable],[hidden],[aria-hidden='true'],[inert]";
const blockTags = new Set(["BR", "DIV", "P", "PRE", "LI", "TR", "UL", "OL", "BLOCKQUOTE", "H1", "H2", "H3", "H4"]);

function displayed(element: Element): boolean {
  const style = element.ownerDocument.defaultView?.getComputedStyle(element);
  return !element.matches(excluded) && style?.display !== "none" &&
    style?.visibility !== "hidden" && style?.visibility !== "collapse" && style?.opacity !== "0";
}

export function renderedText(element: Element): string {
  for (let cursor: Element | null = element; cursor; cursor = cursor.parentElement) {
    if (!displayed(cursor)) return "";
  }
  let value = "";
  let visited = 0;
  const append = (node: Node, depth: number) => {
    if (++visited > 10_000 || depth > 60 || value.length > 1_000_000) return;
    if (node.nodeType === 3) {
      value += node.nodeValue ?? "";
      return;
    }
    if (node.nodeType !== 1) return;
    const child = node as Element;
    if (!displayed(child)) return;
    const isBlock = blockTags.has(child.tagName);
    if (isBlock && value && !value.endsWith("\n")) value += "\n";
    for (const descendant of child.childNodes) {
      append(descendant, depth + 1);
      if (visited > 10_000 || value.length > 1_000_000) break;
    }
    if (isBlock && !value.endsWith("\n")) value += "\n";
  };
  append(element, 0);
  return visited > 10_000 || value.length > 1_000_000 ? "" : value.trim();
}

export function watchConversation(options: {
  window: Window & typeof globalThis;
  provider: Provider;
  approvedURL: string;
  session: string;
  extract: (document: Document) => Turn[];
  deliver: (snapshot: Snapshot) => void;
  now?: () => number;
  authorized?: () => Promise<boolean>;
}): () => void {
  const { window, provider, approvedURL, session, extract, deliver } = options;
  const document = window.document;
  const route = selectedRoute(provider, approvedURL);
  const now = options.now ?? Date.now;
  if (!route || selectedRoute(provider, window.location.href)?.url !== route.url) return () => {};

  let stopped = false;
  let timer = 0;
  let stabilization = 0;
  let previous = "";
  let reading = false;
  let pending = false;
  const answers = new Map<string, { text: string; since: number }>();

  const stop = () => {
    stopped = true;
    observer.disconnect();
    window.clearTimeout(timer);
    window.clearTimeout(stabilization);
    window.clearInterval(poll);
    window.clearInterval(consentPoll);
    window.removeEventListener("pagehide", stop);
    document.removeEventListener("visibilitychange", schedule);
  };

  const read = async () => {
    if (stopped) return;
    if (selectedRoute(provider, window.location.href)?.url !== route.url) {
      stop();
      return;
    }
    if (document.visibilityState !== "visible") return;
    if (reading) {
      pending = true;
      return;
    }
    reading = true;
    try {
      if (options.authorized && !await options.authorized()) {
        stop();
        return;
      }
      if (stopped || selectedRoute(provider, window.location.href)?.url !== route.url ||
          document.visibilityState !== "visible") return;
      const timestamp = now();
      const turns = extract(document).slice(0, 1_000);
      const messages = turns.map((turn, position): Snapshot["messages"][number] => {
        if (turn.role === "user") return { ...turn, status: "final" };
        const key = turn.source_message_key ?? `position:${position}`;
        const known = answers.get(key);
        const since = known?.text === turn.text ? known.since : timestamp;
        answers.set(key, { text: turn.text, since });
        return { ...turn, status: timestamp - since >= 2_000 ? "final" : "streaming" };
      });
      const current = new Set(turns.map((turn, position) => turn.source_message_key ?? `position:${position}`));
      for (const key of answers.keys()) {
        if (!current.has(key)) answers.delete(key);
      }
      if (!messages.length) return;
      const next = JSON.stringify(messages);
      if (next === previous) return;
      previous = next;
      const snapshot: Snapshot = {
        schema_version: 1, provider, source_kind: "browser", source_key: route.id,
        session_key: session, source_url: route.url, observed_at: timestamp, completeness: "partial", messages,
      };
      if (new TextEncoder().encode(JSON.stringify(snapshot)).length <= 8 * 1024 * 1024) deliver(snapshot);
      window.clearTimeout(stabilization);
      if (messages.some((message) => message.status === "streaming")) stabilization = window.setTimeout(read, 2_000);
    } finally {
      reading = false;
      if (pending && !stopped) {
        pending = false;
        schedule();
      }
    }
  };

  const schedule = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(read, 300);
  };
  const observer = new window.MutationObserver(schedule);
  observer.observe(document.documentElement, { childList: true, subtree: true, characterData: true, attributes: true });
  const poll = window.setInterval(() => {
    if (selectedRoute(provider, window.location.href)?.url !== route.url) stop();
  }, 250);
  const consentPoll = options.authorized ? window.setInterval(() => {
    if (document.visibilityState === "visible" && !reading) {
      void options.authorized?.().then((allowed) => { if (!allowed) stop(); }, stop);
    }
  }, 2_000) : 0;
  window.addEventListener("pagehide", stop, { once: true });
  document.addEventListener("visibilitychange", schedule);
  schedule();
  return stop;
}
