import assert from "node:assert/strict";
import { test } from "node:test";

import { isCovered, isWebAppWindow, parseWindowList } from "../src/windowlist";

// As Orbital writes it: number, keyboard, how it stands, title, tabs between.
const LIST = ["9\t1\t2\tYouTube — Nightly", "8\t0\t5\tNovo terminal — Terminal", "7\t0\t1\tPasta pessoal — Gestor de Arquivos", "6\t0\t3\tDocuments — Gestor", "5\t0\t0\t", "4\t0\t4\tConfigurações"].join("\n");

test("each state of Orbital's list is read", () => {
  const windows = parseWindowList(LIST + "\n");
  assert.deepEqual(
    windows.map((w) => [w.id, w.focused, w.hidden, w.maximized, w.ownButtons, w.seeThrough]),
    [
      [9, true, false, true, false, false],
      [8, false, false, true, true, true],
      [7, false, true, false, false, false],
      [6, false, false, true, true, false],
      [4, false, false, true, false, true],
    ],
  );
});

test("windows without a title (the window program's helpers) are left out", () => {
  assert.equal(parseWindowList(LIST).some((w) => w.id === 5), false);
});

test("a title with tabs in it is kept whole", () => {
  assert.equal(parseWindowList("3\t1\t0\ta\tb")[0].title, "a b");
});

test("an empty list is no windows", () => {
  assert.deepEqual(parseWindowList(""), []);
});

test("the desktop rests under an opaque window as large as the screen", () => {
  assert.equal(isCovered(parseWindowList("9\t1\t2\tFirefox"), false), true);
  assert.equal(isCovered(parseWindowList("9\t1\t3\tFiles"), false), true);
});

test("it goes on under a see-through one, a hidden one, a small one, or when it shows something over them", () => {
  assert.equal(isCovered(parseWindowList("8\t1\t5\tTerminal"), false), false);
  assert.equal(isCovered(parseWindowList("8\t1\t4\tSettings"), false), false);
  assert.equal(isCovered(parseWindowList("7\t0\t1\tHidden"), false), false);
  assert.equal(isCovered(parseWindowList("6\t1\t0\tSmall"), false), false);
  assert.equal(isCovered(parseWindowList("9\t1\t2\tFirefox"), true), false);
  assert.equal(isCovered([], false), false);
});

test("the window of a site installed as an app is told from the browser's", () => {
  assert.ok(isWebAppWindow("Squoosh — Squoosh in Nightly", "Squoosh"));
  assert.ok(isWebAppWindow("Squoosh in Nightly", "Squoosh"));
  assert.ok(!isWebAppWindow("Squoosh — Nightly", "Squoosh"));
  assert.ok(!isWebAppWindow("Maps — Other Squoosh in Nightly", "Squoosh"));
});
