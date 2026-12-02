// The interface catalogs stay in step with each other and with the code.
//
// `crates/core/locales/en.json` is the source of truth for the keys; every other
// language file must hold exactly the same set, with no empty text. Then the
// keys the app asks for are checked against the catalogs, so a typo fails here
// instead of drawing a raw key in front of a user (the catalog's fallback only
// covers a language that is missing a text, not a key nobody wrote).
//
// Run it with `node scripts/check-locales.mjs`; CI runs it on every pull request.

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const LOCALES = "crates/core/locales";
const DEFAULT = "en";
const SOURCE_ROOTS = ["crates/app/src", "crates/core/src"];

/** Every `.json` in the locales folder, keyed by its language code. */
function readCatalogs() {
  const catalogs = {};
  for (const name of readdirSync(LOCALES).sort()) {
    if (!name.endsWith(".json")) continue;
    const code = name.slice(0, -".json".length);
    const path = join(LOCALES, name);
    const raw = readFileSync(path, "utf8");
    const parsed = JSON.parse(raw);
    if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
      fail(`${path} is not a JSON object of key → text`);
    }
    catalogs[code] = parsed;
  }
  if (!catalogs[DEFAULT]) fail(`${LOCALES}/${DEFAULT}.json is missing`);
  return catalogs;
}

const problems = [];

function fail(message) {
  problems.push(message);
}

function checkParity(catalogs) {
  const english = Object.keys(catalogs[DEFAULT]);
  const englishSet = new Set(english);
  for (const [code, catalog] of Object.entries(catalogs)) {
    const keys = new Set(Object.keys(catalog));
    for (const key of english) {
      if (!keys.has(key)) fail(`${code}.json is missing \`${key}\``);
    }
    for (const key of keys) {
      if (!englishSet.has(key)) fail(`${code}.json holds \`${key}\`, which ${DEFAULT}.json does not`);
      const text = catalog[key];
      if (typeof text !== "string") fail(`${code}.json: \`${key}\` is not text`);
      // A value that is only a space is legitimate (a separator that one language
      // needs and another does not); the catalog treats only "" as missing.
      else if (text === "") fail(`${code}.json: \`${key}\` is empty`);
    }
  }
  return english.length;
}

/** Every file under `root`, recursively. */
function* files(root) {
  for (const entry of readdirSync(root)) {
    const path = join(root, entry);
    if (statSync(path).isDirectory()) yield* files(path);
    else if (path.endsWith(".rs")) yield path;
  }
}

/** The literal keys the code asks `language::text` for. */
function literalKeys() {
  const asked = new Map();
  for (const root of SOURCE_ROOTS) {
    for (const path of files(root)) {
      const source = readFileSync(path, "utf8");
      for (const match of source.matchAll(/language::text\(\s*[^,]+,\s*"([^"]+)"/g)) {
        asked.set(match[1], path);
      }
    }
  }
  return asked;
}

function checkAskedKeys(catalogs, asked) {
  const english = catalogs[DEFAULT];
  for (const [key, path] of asked) {
    if (!(key in english)) fail(`${path} asks for \`${key}\`, which ${DEFAULT}.json does not have`);
  }
  return asked.size;
}

const catalogs = readCatalogs();
const keys = checkParity(catalogs);
const asked = checkAskedKeys(catalogs, literalKeys());

if (problems.length > 0) {
  console.error(`The interface catalogs are out of step (${problems.length}):`);
  for (const problem of problems) console.error(`  ${problem}`);
  console.error(
    "\nAdd, rename or delete the key in every language at once, or fix the key the code asks for.",
  );
  process.exit(1);
}

const languages = Object.keys(catalogs).sort().join(", ");
console.log(
  `Catalogs in step: ${keys} keys in ${languages}; ${asked} keys asked for by the code, all present.`,
);
