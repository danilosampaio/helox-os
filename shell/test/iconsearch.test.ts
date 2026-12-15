import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { EMOJI } from "../src/emoji";
import { FLUENT } from "../src/fluent";
import { FLUENT_LINUX } from "../src/fluentlinux";
import { iconFile } from "../src/icons";
import { plain, searchIcons } from "../src/iconsearch";

const ALL = [...FLUENT_LINUX.map((name) => `fluent-linux/${name}`), ...FLUENT, ...EMOJI.map((name) => `emoji/${name}`)];
// static/icons/words.js sets a global; read here as the page would.
const words: Record<string, string> = (() => {
  const box: { __heloxIconWords?: Record<string, string> } = {};
  new Function("window", readFileSync(new URL("../static/icons/words.js", import.meta.url), "utf8"))(box);
  return box.__heloxIconWords!;
})();

test("nothing typed finds every icon", () => {
  assert.equal(searchIcons(ALL, "", words).length, ALL.length);
  assert.equal(searchIcons(ALL, "  ", words).length, ALL.length);
});

test("a word must begin a word, not be found inside one", () => {
  const found = searchIcons(ALL, "te", words);
  assert.ok(found.length > 0);
  assert.equal(found.includes("emoji/battery"), false, "battery has no word beginning with te");
  assert.ok(found.includes("emoji/telephone"));
});

test("Portuguese and English words find the same things", () => {
  for (const asked of ["jogo", "game", "terminal", "navegador", "browser", "musica", "música", "gato", "foguete"]) {
    assert.ok(searchIcons(ALL, asked, words).length > 0, `nothing for "${asked}"`);
  }
  assert.ok(searchIcons(ALL, "foguete", words).includes("emoji/rocket"));
  assert.ok(searchIcons(ALL, "navegador", words).includes("globe"));
  assert.ok(searchIcons(ALL, "terminal", words).includes("code-block"));
});

test("accents and capitals do not matter", () => {
  assert.equal(plain("Música Ação"), "musica acao");
  assert.deepEqual(searchIcons(ALL, "MÚSICA", words), searchIcons(ALL, "musica", words));
});

test("every word typed must match, and those found by their name come first", () => {
  const cats = searchIcons(ALL, "cat face", words);
  assert.equal(cats[0], "emoji/cat-face");
  assert.deepEqual(searchIcons(ALL, "cat face", null), ["emoji/cat-face"]);
  assert.equal(cats.includes("emoji/rocket"), false);
  const rocket = searchIcons(ALL, "rocket", words);
  assert.equal(rocket[0], "emoji/rocket");
});

test("without the words file yet, only names are searched", () => {
  assert.equal(searchIcons(ALL, "navegador", null).length, 0);
  assert.ok(searchIcons(ALL, "globe", null).includes("globe"));
});

test("every icon has its file, and the words file names only icons that exist", () => {
  const here = new URL("../static/", import.meta.url);
  for (const icon of ALL) readFileSync(new URL(iconFile(icon), here));
  const known = new Set(ALL);
  assert.deepEqual(Object.keys(words).filter((icon) => !known.has(icon)), []);
});

test("an app's icon of the dock's set is found by the names that program is known by, in either language", () => {
  const found = (asked: string) => searchIcons(ALL, asked, words);
  assert.ok(found("nautilus").includes("fluent-linux/file-manager"));
  assert.ok(found("navegador").includes("fluent-linux/web-browser"));
  assert.ok(found("gimp").includes("fluent-linux/gimp"));
});
