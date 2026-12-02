import assert from "node:assert/strict";
import test from "node:test";

import {
  canFrameReceiveFill,
  isDomainMatch,
  isInsecureFill,
  isValidWebAuthnRpId,
} from "../src/services/domain.ts";

test("never fills an https login into an http page", () => {
  assert.equal(isInsecureFill("https://bank.com", "http://bank.com"), true);
  assert.equal(isInsecureFill("bank.com", "http://bank.com"), true);
  assert.equal(isInsecureFill("", "http://bank.com"), true);
  assert.equal(isInsecureFill("https://bank.com", "https://bank.com"), false);
  assert.equal(isInsecureFill("http://old.site", "http://old.site"), false);
  assert.equal(isInsecureFill("192.168.1.1", "http://192.168.1.1"), false);
  assert.equal(isInsecureFill("https://localhost", "http://localhost:3000"), false);
  assert.equal(isInsecureFill("https://localhost.evil.com", "http://localhost.evil.com"), true);
});

test("popup fill skips frames from other sites", () => {
  const frame = (host, isTop) => ({ origin: `https://${host}`, hostname: host, isTop });
  assert.equal(canFrameReceiveFill("https://bank.com", frame("ads.example", false)), false);
  assert.equal(canFrameReceiveFill("https://bank.com", frame("login.bank.com", false)), true);
  assert.equal(canFrameReceiveFill("https://bank.com", frame("bank.com", true)), true);
  assert.equal(canFrameReceiveFill("", frame("ads.example", false)), false);
});

test("domain and passkey RP matching respects label boundaries", () => {
  assert.equal(isDomainMatch("https://google.com", "accounts.google.com"), true);
  assert.equal(isDomainMatch("https://google.com", "evil-google.com"), false);
  assert.equal(isDomainMatch("https://google.com", "google.com.evil.com"), false);
  assert.equal(isValidWebAuthnRpId("login.example.com", "example.com"), true);
  assert.equal(isValidWebAuthnRpId("evil.com", "example.com"), false);
  assert.equal(isValidWebAuthnRpId("a.github.io", "github.io"), false);
});
