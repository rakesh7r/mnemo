import { renderedText, type Turn } from "../capture.js";

export function geminiTurns(document: Document): Turn[] {
  if (document.querySelector("[data-testid='temporary-chat-indicator'],[data-testid='temporary-chat-banner']")) return [];
  const turns: Turn[] = [];
  const seen = new Set<string>();
  let total = 0;
  for (const row of document.querySelectorAll("main user-query, main model-response")) {
    const isUser = row.localName === "user-query";
    const textElement = row.querySelector(isUser ? ".query-text" : ".model-response-text");
    const key = row.getAttribute("data-message-id") ?? row.getAttribute("id");
    if (!textElement || !key || !/^[a-zA-Z0-9_-]{1,256}$/.test(key) || seen.has(key)) continue;
    const text = renderedText(textElement);
    if (!text) continue;
    total += text.length;
    if (total > 2_000_000) break;
    turns.push({ role: isUser ? "user" : "assistant", source_message_key: key, text });
    seen.add(key);
    if (turns.length >= 1_000) break;
  }
  return turns;
}
