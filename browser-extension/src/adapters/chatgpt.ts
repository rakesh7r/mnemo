import { renderedText, type Turn } from "../capture.js";

export function chatgptTurns(document: Document): Turn[] {
  if (document.querySelector("[data-testid='temporary-chat-badge'],[data-testid='temporary-chat-banner']")) return [];
  const messages: Turn[] = [];
  let textLength = 0;
  const accepted = new Set<string>();
  for (const row of document.querySelectorAll("main [data-message-author-role][data-message-id]")) {
    const role = row.getAttribute("data-message-author-role");
    const key = row.getAttribute("data-message-id");
    if ((role !== "user" && role !== "assistant") || !key || !/^[a-zA-Z0-9_-]{1,256}$/.test(key) || accepted.has(key)) continue;
    const text = renderedText(row);
    if (!text) continue;
    textLength += text.length;
    if (textLength > 2_000_000) break;
    messages.push({ role, source_message_key: key, text });
    accepted.add(key);
    if (messages.length >= 1_000) break;
  }
  return messages;
}
