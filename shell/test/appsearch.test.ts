import assert from "node:assert/strict";
import { test } from "node:test";

import { searchApps } from "../src/appsearch";

const apps = [{ title: "Arquivos", program: "COSMIC Files" }, { title: "Navegador", program: "Firefox" }, { title: "Configurações" }, { title: "Firefly" }];
const found = (typed: string) => searchApps(apps, typed).map((app) => app.title);

test("an app is found by its title, without accents or capitals", () => {
  assert.deepEqual(found("configuracoes"), ["Configurações"]);
  assert.deepEqual(found(" NAVE"), ["Navegador"]);
});

test("and, after those, by its program's own name", () => {
  assert.deepEqual(found("firefox"), ["Navegador"]);
  assert.deepEqual(found("fire"), ["Firefly", "Navegador"]);
  assert.deepEqual(found("cosmic"), ["Arquivos"]);
});

test("nothing typed finds each app once, and what no app is called finds none", () => {
  assert.deepEqual(found(""), ["Arquivos", "Navegador", "Configurações", "Firefly"]);
  assert.deepEqual(found("chrome"), []);
});
