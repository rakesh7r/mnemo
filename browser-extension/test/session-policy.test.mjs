import assert from "node:assert/strict";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { JSDOM } from "jsdom";
import { checkedSnapshot, permitsFrame } from "../build/session-policy.js";
import { watchConversation } from "../build/capture.js";

const grant = {
  tabId: 4, provider: "chatgpt", url: "https://chatgpt.com/c/test",
  nonce: "fixture", generation: 3,
};
const tab = { id: 4, active: true, incognito: false, url: grant.url };
const sender = { id: "extension", frameId: 0, origin: "https://chatgpt.com", url: grant.url, tab };

test("browser frames require exact selected route, top-level origin, active non-incognito tab and nonce", () => {
  assert.equal(permitsFrame(grant, "fixture", sender, tab, "extension"), true);
  assert.equal(permitsFrame(grant, "stale", sender, tab, "extension"), false);
  assert.equal(permitsFrame(grant, "fixture", sender, { ...tab, incognito: true }, "extension"), false);
  assert.equal(permitsFrame(grant, "fixture", sender, { ...tab, active: false }, "extension"), false);
  assert.equal(permitsFrame(grant, "fixture", { ...sender, origin: "https://other.test" }, tab, "extension"), false);
  assert.equal(permitsFrame(grant, "fixture", { ...sender, frameId: 3 }, tab, "extension"), false);
});

test("browser payloads are reconstructed and reject forged identity and duplicate message keys", () => {
  const raw = {
    schema_version: 1, provider: "chatgpt", source_kind: "browser",
    source_key: "test", session_key: "fixture", source_url: grant.url, observed_at: 1,
    messages: [{ role: "user", source_message_key: "frame", text: "fixture", status: "final", metadata: "discard" }],
  };
  const result = checkedSnapshot(raw, grant);
  assert.equal(result.completeness, "partial");
  assert.equal(result.messages[0].metadata, undefined);
  assert.equal(checkedSnapshot({ ...raw, provider: "claude" }, grant), undefined);
  assert.equal(checkedSnapshot({ ...raw, messages: [...raw.messages, ...raw.messages] }, grant), undefined);
});

test("an unauthorized session never reads provider DOM", async () => {
  const { window } = new JSDOM("<main>Fixture</main>", {
    url: grant.url, pretendToBeVisual: true,
  });
  let checked = 0;
  let reads = 0;
  const stop = watchConversation({
    window, provider: "chatgpt", session: "fixture", approvedURL: grant.url,
    extract: () => { reads += 1; return []; }, deliver: () => assert.fail("unexpected payload"),
    authorized: async () => { checked += 1; return false; },
  });
  try {
    await wait(400);
    assert.equal(checked, 1);
    assert.equal(reads, 0);
  } finally {
    stop();
    window.close();
  }
});
