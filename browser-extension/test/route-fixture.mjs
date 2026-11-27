import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { JSDOM } from "jsdom";
import { watchConversation } from "../build/capture.js";

export async function verifyMutation({ html, href, provider, extract, reply, differentPath }) {
  const { window } = new JSDOM(html, { url: href, pretendToBeVisual: true });
  const observed = [];
  let clock = 10;
  const stop = watchConversation({
    window, approvedURL: href, provider, session: "synthetic", extract,
    now: () => clock, deliver: (snapshot) => observed.push(snapshot),
  });
  try {
    const output = window.document.querySelector(reply);
    assert.ok(output);
    await wait(360);
    assert.equal(observed.length, 1);
    assert.equal(observed.at(-1).messages.at(-1).status, "streaming");
    clock += 200;
    output.textContent = "Updated fixture text";
    await wait(360);
    assert.equal(observed.at(-1).messages.at(-1).text, "Updated fixture text");
    clock += 2_100;
    output.classList.add("stable");
    await wait(360);
    assert.equal(observed.at(-1).messages.at(-1).status, "final");
    assert.equal(observed.length, 3);
    window.history.pushState(null, "", differentPath);
    output.textContent = "Unapproved fixture text";
    await wait(360);
    assert.equal(observed.length, 3);
  } finally {
    stop();
    window.close();
  }
}
