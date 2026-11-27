import { chatgptTurns } from "./adapters/chatgpt.js";
import { claudeTurns } from "./adapters/claude.js";
import { geminiTurns } from "./adapters/gemini.js";
import { watchConversation } from "./capture.js";
import type { Grant } from "./session-policy.js";

const adapters = { chatgpt: chatgptTurns, claude: claudeTurns, gemini: geminiTurns };
let stopPrevious: (() => void) | undefined;

export function start(grant: Grant) {
  stopPrevious?.();
  if (chrome.extension.inIncognitoContext || window !== window.top) return;
  const send = (operation: string, snapshot?: unknown) =>
    chrome.runtime.sendMessage({ operation, nonce: grant.nonce, snapshot })
      .then((reply) => reply?.ok === true, () => false);
  const stop = watchConversation({
    window, provider: grant.provider, session: grant.nonce,
    approvedURL: grant.url, extract: adapters[grant.provider],
    authorized: () => send("authorize"),
    deliver: async (snapshot) => {
      if (!await send("snapshot", snapshot)) stop();
    },
  });
  stopPrevious = stop;
}
