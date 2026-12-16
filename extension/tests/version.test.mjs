import assert from "node:assert/strict";
import test from "node:test";

import { compareVersions, versionMismatch } from "../src/services/version.ts";

test("versions compare numerically, part by part", () => {
  assert.ok(compareVersions("2026.9.0", "2026.11.0") < 0);
  assert.ok(compareVersions("2026.11.1", "2026.11.0") > 0);
  assert.equal(compareVersions("2026.11", "2026.11.0"), 0);
  assert.equal(compareVersions("v2026.11.0-beta.1", "2026.11.0"), 0);
});

test("the notice says which side to update, and stays quiet otherwise", () => {
  assert.equal(versionMismatch("2026.11.0", "2026.12.0"), "extension-older");
  assert.equal(versionMismatch("2026.12.0", "2026.11.0"), "app-older");
  assert.equal(versionMismatch("2026.11.0", "2026.11.0"), null);
  assert.equal(versionMismatch("2026.11.0", ""), null); // app version unknown
  assert.equal(versionMismatch("0.0.0", "2026.11.0"), null); // not running as an extension
});
