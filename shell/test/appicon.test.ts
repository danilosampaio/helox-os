import assert from "node:assert/strict";
import { test } from "node:test";

import { guessIcon } from "../src/appicon";
import { FLUENT_LINUX } from "../src/fluentlinux";

const names = { neverball: "neverball", gimp: "gimp", "dosbox": "dosbox" };

test("an installed app gets the set's icon for that program, by its binary or its name", () => {
  assert.equal(guessIcon("Neverball", "/usr/games/neverball/neverball", names), "fluent-linux/neverball");
  assert.equal(guessIcon("GIMP", "/usr/bin/gimp-2.10", names), "fluent-linux/gimp");
  assert.equal(guessIcon("DOSBox", "/usr/bin/x", names), "fluent-linux/dosbox");
});

test("else one for what its name says, else the set's picture of an app", () => {
  assert.equal(guessIcon("Neverball", "/usr/games/neverball/neverball", null), "fluent-linux/applications-games");
  assert.equal(guessIcon("Periodic Table", "/usr/bin/periodictable", {}), "fluent-linux/applications-science");
  assert.equal(guessIcon("Something", "/usr/bin/something", null), "fluent-linux/application-default-icon");
});

test("every icon guessed is one of the set", () => {
  for (const name of ["game", "chem", "video", "music", "image", "edit", "term", "web", "mail", "chat", "calc", "book", "file", "clock", "emul", "other"]) {
    const icon = guessIcon(name, "", null);
    assert.ok(FLUENT_LINUX.includes(icon.replace("fluent-linux/", "")), `${name} -> ${icon}`);
  }
});
