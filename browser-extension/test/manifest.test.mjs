import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { providers, hostPermission } from "../build/providers.js";

test("site permissions are individually optional; incognito and startup DOM capture are off", async () => {
  const manifest = JSON.parse(await readFile(new URL("../build/manifest.json", import.meta.url)));
  assert.equal(manifest.manifest_version, 3);
  assert.equal(manifest.incognito, "not_allowed");
  assert.equal(manifest.host_permissions, undefined);
  assert.equal(manifest.content_scripts, undefined);
  assert.deepEqual(manifest.optional_host_permissions,
    Object.keys(providers).flatMap((provider) => hostPermission(provider).origins));
});
