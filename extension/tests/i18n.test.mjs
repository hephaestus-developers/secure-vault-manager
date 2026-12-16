import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";

import { t, TRANSLATED_KEYS } from "../src/services/i18n.ts";
import { themedCss } from "../src/services/prefs.ts";

function sourceFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? sourceFiles(join(dir, e.name)) : e.name.endsWith(".ts") ? [join(dir, e.name)] : [],
  );
}

// Every string literal passed to t(...) anywhere in the extension.
const used = new Set();
// All source text but the dictionary, for keys picked by a condition: t(a ? "x" : "y").
let sources = "";
for (const file of sourceFiles(new URL("../src", import.meta.url).pathname)) {
  if (!file.endsWith("i18n.ts")) sources += readFileSync(file, "utf8");
  for (const m of readFileSync(file, "utf8").matchAll(/(?<![\w.])t\(\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)')/g)) {
    used.add((m[1] ?? m[2]).replace(/\\"/g, '"'));
  }
}

test("no translation is left over from removed UI", () => {
  const quoted = (k) => sources.includes(JSON.stringify(k)) || sources.includes(`'${k}'`);
  const unused = TRANSLATED_KEYS.filter((k) => !used.has(k) && !quoted(k));
  assert.deepEqual(unused, []);
});

const placeholders = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

test("every string shown in the extension has a Vietnamese translation", () => {
  const known = new Set(TRANSLATED_KEYS);
  const missing = [...used].filter((k) => !known.has(k));
  assert.deepEqual(missing, []);
  assert.ok(used.size > 150, `only ${used.size} strings found: is the scan broken?`);
});

test("translations keep the same placeholders as the English text", () => {
  // Default language is Vietnamese (the desktop app's default).
  for (const key of TRANSLATED_KEYS) {
    assert.deepEqual(placeholders(t(key)), placeholders(key), key);
  }
});

test("placeholders are filled, and Vietnamese is the default language", () => {
  assert.equal(t("Unlock"), "Mở khóa");
  assert.equal(t("Filled {name}", { name: "GitHub" }), "Đã điền GitHub");
  assert.equal(t("Not in the dictionary {x}", { x: 1 }), "Not in the dictionary 1");
});

test("in-page styles follow the app theme, not the OS", () => {
  const css = "a{color:#fff}@media (prefers-color-scheme: light){a{color:#000}}";
  assert.match(themedCss(css, "light"), /@media all\{a\{color:#000\}\}/);
  assert.match(themedCss(css, "dark"), /@media not all\{/);
});
