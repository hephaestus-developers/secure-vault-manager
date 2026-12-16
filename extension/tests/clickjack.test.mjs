import assert from "node:assert/strict";
import test from "node:test";

import { MIN_VISIBLE_MS, markShown, refuseActivation } from "../src/content/ui/clickjack-guard.ts";

// A minimal DOM: one host attached to <html>, a control inside its shadow tree.
function setup({ hostStyle = {}, htmlStyle = {}, hit = "host" } = {}) {
  const html = { parentElement: null, style: { opacity: "1", ...htmlStyle } };
  const host = {
    isConnected: true,
    parentElement: html,
    style: { opacity: "1", ...hostStyle },
    contains: (el) => el === host,
  };
  const control = { getBoundingClientRect: () => ({ left: 10, top: 10, width: 100, height: 30 }) };
  const base = { display: "block", visibility: "visible", opacity: "1", filter: "none" };
  globalThis.getComputedStyle = (el) => ({ ...base, ...el.style });
  globalThis.window = { innerWidth: 800, innerHeight: 600 };
  globalThis.document = { elementFromPoint: () => (hit === "host" ? host : { other: true }) };
  return { host, control };
}

const trusted = { isTrusted: true };
const shownLongAgo = (host) => {
  markShown(host);
  const realNow = performance.now.bind(performance);
  const start = realNow();
  performance.now = () => start + MIN_VISIBLE_MS + 50;
  return () => (performance.now = realNow);
};

test("synthetic events from page script never activate", () => {
  const { host, control } = setup();
  const restore = shownLongAgo(host);
  assert.equal(refuseActivation({ isTrusted: false }, host, control), "untrusted");
  assert.equal(refuseActivation(trusted, host, control), null);
  restore();
});

test("a click right after the surface appears is ignored", () => {
  const { host, control } = setup();
  markShown(host);
  assert.equal(refuseActivation(trusted, host, control), "too-soon");
});

test("a transparent or hidden surface cannot be activated", () => {
  for (const opts of [
    { hostStyle: { opacity: "0" } },
    { hostStyle: { visibility: "hidden" } },
    { hostStyle: { filter: "opacity(0)" } },
    { htmlStyle: { opacity: "0.1" } },
    { htmlStyle: { display: "none" } },
  ]) {
    const { host, control } = setup(opts);
    const restore = shownLongAgo(host);
    assert.equal(refuseActivation(trusted, host, control), "hidden", JSON.stringify(opts));
    restore();
  }
  // A dark-mode filter on the page keeps the surface usable.
  const { host, control } = setup({ htmlStyle: { filter: "invert(1) hue-rotate(180deg)" } });
  const restore = shownLongAgo(host);
  assert.equal(refuseActivation(trusted, host, control), null);
  restore();
});

test("a surface covered by page content cannot be activated", () => {
  const { host, control } = setup({ hit: "page" });
  const restore = shownLongAgo(host);
  assert.equal(refuseActivation(trusted, host, control), "covered");
  restore();
});
