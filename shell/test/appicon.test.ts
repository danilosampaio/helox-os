import assert from "node:assert/strict";
import { test } from "node:test";

import { guessIcon } from "../src/appicon";
import { FLUENT } from "../src/fluent";

test("an installed app gets an icon by what its name says", () => {
  assert.equal(guessIcon("Neverball", "/usr/games/neverball/neverball"), "puzzle-piece");
  assert.equal(guessIcon("Periodic Table", "/usr/bin/periodictable"), "molecule");
  assert.equal(guessIcon("Something", "/usr/bin/something"), "apps");
});

test("every icon guessed is one of the set", () => {
  for (const name of ["game", "chem", "video", "music", "image", "edit", "term", "web", "mail", "chat", "calc", "book", "file", "clock", "emul", "other"]) {
    assert.ok(FLUENT.includes(guessIcon(name, "")), `${name} -> ${guessIcon(name, "")}`);
  }
});
