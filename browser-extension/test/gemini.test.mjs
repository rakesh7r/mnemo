import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import { geminiTurns } from "../build/adapters/gemini.js";
import { verifyMutation } from "./route-fixture.mjs";

const html = `<main>
  <user-query data-message-id="g-user"><div class="query-text">Question</div></user-query>
  <model-response data-message-id="g-assistant">
    <div class="model-response-text">Answer</div><button>Unrelated UI action</button>
  </model-response>
  <model-response><div class="model-response-text">No stable identity</div></model-response>
</main>`;
const href = "https://gemini.google.com/app/fixture";

test("Gemini captures only visible identified queries and replies", () => {
  const { window } = new JSDOM(html);
  assert.deepEqual(geminiTurns(window.document), [
    { role: "user", source_message_key: "g-user", text: "Question" },
    { role: "assistant", source_message_key: "g-assistant", text: "Answer" },
  ]);
  window.document.querySelector("main").innerHTML = "<article>Unknown layout</article>";
  assert.deepEqual(geminiTurns(window.document), []);
  window.close();
});

test("Gemini observes changes and stops at the approved route boundary", () =>
  verifyMutation({ html, href, provider: "gemini", extract: geminiTurns,
    reply: "[data-message-id='g-assistant'] .model-response-text", differentPath: "/app/other" }));
