import { renderedText, type Turn } from "../capture.js";

export function claudeTurns(document: Document): Turn[] {
  if (document.querySelector("[data-testid='incognito-chat-indicator'],[data-testid='private-chat-banner']")) return [];
  const turns: Turn[] = [];
  const keys = new Set<string>();
  let total = 0;
  for (const row of document.querySelectorAll("main [data-testid='user-message'], main [data-testid='assistant-message']")) {
    const key = row.closest("[data-message-id]")?.getAttribute("data-message-id");
    if (!key || !/^[a-zA-Z0-9_-]{1,256}$/.test(key) || keys.has(key)) continue;
    const text = renderedText(row);
    if (!text) continue;
    total += text.length;
    if (total > 2_000_000) break;
    const role = row.getAttribute("data-testid") === "user-message" ? "user" : "assistant";
    turns.push({ role, source_message_key: key, text });
    keys.add(key);
    if (turns.length >= 1_000) break;
  }
  return turns;
}
