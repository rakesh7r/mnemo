import assert from "node:assert/strict";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { JSDOM } from "jsdom";
import { selectedRoute, watchConversation } from "../build/capture.js";
import { chatgptTurns } from "../build/adapters/chatgpt.js";

test("ChatGPT extracts explicit roles and skips hidden content, drafts, and private markers", () => {
  const { window } = new JSDOM(`<main>
    <div data-message-author-role="user" data-message-id="user-1">Fixture question<span hidden>secret</span></div>
    <div data-message-author-role="assistant" data-message-id="assistant-1">Fixture answer<pre>let x = 1;</pre></div>
    <textarea data-message-author-role="user" data-message-id="draft-1">draft</textarea>
    <div data-message-author-role="system" data-message-id="system-1">system</div>
  </main>`, { url: "https://chatgpt.com/c/synthetic" });
  assert.deepEqual(chatgptTurns(window.document).map(({ role, text }) => [role, text]), [
    ["user", "Fixture question"], ["assistant", "Fixture answer\nlet x = 1;"],
  ]);
  const privateMarker = window.document.createElement("i");
  privateMarker.dataset.testid = "temporary-chat-badge";
  window.document.body.append(privateMarker);
  assert.deepEqual(chatgptTurns(window.document), []);
  assert.equal(selectedRoute("chatgpt", "https://chatgpt.com/c/test?temporary-chat=true"), undefined);
  window.close();
});

test("ChatGPT mutation capture debounces, finalizes and stops at SPA route boundary", async () => {
  const { window } = new JSDOM(`<main><div data-message-author-role="assistant" data-message-id="reply">A</div></main>`,
    { url: "https://chatgpt.com/c/test", pretendToBeVisual: true });
  const received = [];
  let clock = 1;
  const stop = watchConversation({
    window, provider: "chatgpt", approvedURL: window.location.href, session: "fixture",
    extract: chatgptTurns, deliver: (snapshot) => received.push(snapshot), now: () => clock,
  });
  try {
    await wait(340);
    assert.deepEqual(received.map((entry) => entry.messages[0].status), ["streaming"]);
    clock = 2_101;
    const turn = window.document.querySelector("[data-message-id=reply]");
    turn.setAttribute("class", "rendered");
    await wait(340);
    assert.deepEqual(received.map((entry) => entry.messages[0].status), ["streaming", "final"]);
    window.history.pushState({}, "", "/c/another");
    turn.textContent = "A different conversation";
    await wait(390);
    assert.equal(received.length, 2);
  } finally {
    stop();
    window.close();
  }
});
