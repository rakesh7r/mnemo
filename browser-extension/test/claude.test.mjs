import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import { claudeTurns } from "../build/adapters/claude.js";
import { verifyMutation } from "./route-fixture.mjs";

const html = `<main>
  <article data-message-id="c-user"><div data-testid="user-message">Question</div></article>
  <article data-message-id="c-assistant"><div data-testid="assistant-message">Answer</div></article>
  <article data-message-id="other"><div data-testid="unknown-role">Unrelated</div></article>
  <article data-message-id="c-draft"><div data-testid="user-message" contenteditable>Draft</div></article>
</main>`;
const href = "https://claude.ai/chat/fixture";

test("Claude maps roles only in identified visible chat turns", () => {
  const { window } = new JSDOM(html);
  assert.deepEqual(claudeTurns(window.document), [
    { role: "user", source_message_key: "c-user", text: "Question" },
    { role: "assistant", source_message_key: "c-assistant", text: "Answer" },
  ]);
  window.document.querySelector("main").innerHTML = "<article>Unknown layout</article>";
  assert.deepEqual(claudeTurns(window.document), []);
  window.close();
});

test("Claude observes mutations and stops at SPA route changes", () =>
  verifyMutation({ html, href, provider: "claude", extract: claudeTurns,
    reply: "[data-testid='assistant-message']", differentPath: "/chat/other" }));
