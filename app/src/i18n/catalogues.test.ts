// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.6: the catalogues are complete and valid in all twelve locales.
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { parse, TYPE, type MessageFormatElement } from "@formatjs/icu-messageformat-parser";
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import { LOCALES, SOURCE_LOCALE } from "./locales";

const dir = join(import.meta.dirname, "locales");
const read = (locale: string): Record<string, string> =>
  JSON.parse(readFileSync(join(dir, `${locale}.json`), "utf8")) as Record<string, string>;
const source = read(SOURCE_LOCALE);
const keys = Object.keys(source).sort();

/** The arguments a message uses, with their types: a translation must use the same ones. */
function argumentsOf(elements: readonly MessageFormatElement[], into = new Set<string>()): Set<string> {
  for (const element of elements) {
    if (element.type === TYPE.literal || element.type === TYPE.pound) continue;
    if (element.type === TYPE.tag) {
      argumentsOf(element.children, into);
      continue;
    }
    into.add(`${element.value}:${String(element.type)}`);
    if (element.type === TYPE.plural || element.type === TYPE.select) {
      for (const option of Object.values(element.options)) argumentsOf(option.value, into);
    }
  }
  return into;
}

function productionSources(root: string): string[] {
  return readdirSync(root, { withFileTypes: true, recursive: true })
    .filter((entry) => entry.isFile() && /\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name))
    .map((entry) => join(entry.parentPath, entry.name))
    .filter((path) => !relative(root, path).startsWith("test"));
}

/**
 * A Rust file without its test module: everything from the top-level `#[cfg(test)]` that opens a
 * `mod` (possibly after more attributes). A `#[cfg(test)]` on an indented item stays.
 */
function rustProduction(text: string): string {
  const tests = /^#\[cfg\(test\)\]\n(?:#!?\[[^\n]*\n)*(?:pub(?:\([^)]*\))? )?mod \w+/m.exec(text);
  return tests === null ? text : text.slice(0, tests.index);
}

describe("rustProduction: the Rust code the app runs", () => {
  it("leaves out the test module, attributes between included", () => {
    const code = 'fn a() { m("startFailure.window") }\n#[cfg(test)]\n#[allow(clippy::unwrap_used)] // why\nmod tests {\n  "startFailure.other"\n}\n';
    expect(rustProduction(code)).toBe('fn a() { m("startFailure.window") }\n');
  });

  it("keeps an indented test-only item and the code after it", () => {
    const code = 'impl A {\n    #[cfg(test)]\n    fn t() {}\n}\nfn b() { "k" }\n';
    expect(rustProduction(code)).toBe(code);
  });
});

describe("R-3.6.6: message catalogues", () => {
  it("has exactly one catalogue per launch locale", () => {
    const files = readdirSync(dir).filter((f) => f.endsWith(".json")).map((f) => f.replace(/\.json$/, "")).sort();
    expect(files).toEqual([...LOCALES].sort());
  });

  it.each(LOCALES)("%s has every key of the source catalogue and no others", (locale) => {
    expect(Object.keys(read(locale)).sort()).toEqual(keys);
  });

  it.each(LOCALES)("%s: every message is valid ICU with the source's arguments", (locale) => {
    const catalogue = read(locale);
    for (const key of keys) {
      const message = catalogue[key] ?? "";
      expect(message.trim(), `${locale} ${key} is empty`).not.toBe("");
      const parsed = parse(message, { requiresOtherClause: true });
      expect(argumentsOf(parsed), `${locale} ${key}`).toEqual(argumentsOf(parse(source[key] ?? "")));
    }
  });

  it("de-CH never uses ß", () => {
    for (const [key, message] of Object.entries(read("de-CH"))) expect(message, key).not.toContain("ß");
  });

  it("French puts a no-break space before a colon and a narrow one before ? ! ;", () => {
    // An ordinary space there lets the line break before the sign, which French typography never does.
    for (const [key, message] of Object.entries(read("fr-FR"))) {
      expect(message, key).not.toMatch(/[ \u202f]:/);
      expect(message, key).not.toMatch(/[ \u00a0][?!;]/);
    }
  });

  it("Swedish says every other one, and writes 2:a, 21:a but 11:e, 12:e", () => {
    const intl = createIntl({ locale: "sv", messages: read("sv") });
    const say = (id: string, values: Record<string, string | number>) => intl.formatMessage({ id }, values);
    expect(say("rule.interval", { unit: "day", n: 2 })).toBe("varannan dag");
    expect(say("rule.interval", { unit: "week", n: 2 })).toBe("varannan vecka");
    expect(say("rule.interval", { unit: "year", n: 2 })).toBe("vartannat år");
    expect(say("rule.interval", { unit: "month", n: 1 })).toBe("varje månad");
    expect(say("rule.interval", { unit: "month", n: 3 })).toBe("var 3:e månad");
    expect(say("rule.interval", { unit: "day", n: 22 })).toBe("var 22:a dag");
    expect(say("rule.interval", { unit: "day", n: 12 })).toBe("var 12:e dag");
    expect(say("rule.monthOn", { n: 2, day: 15 })).toBe("varannan månad den 15:e");
    expect(say("rule.monthLast", { n: 1 })).toBe("sista dagen i varje månad");
    expect(say("rule.monthLast", { n: 2 })).toBe("sista dagen varannan månad");
    expect(say("rule.monthWeekday", { n: 2, nth: "first", day: "mon" })).toBe("första måndagen varannan månad");
    expect(say("rule.monthWeekday", { n: 1, nth: "last", day: "fri" })).toBe("sista fredagen i varje månad");
  });

  it("German declines Agent as a German noun, never the English plural (product owner, 2026-11-30)", () => {
    // der Agent, des/dem/den Agenten, die Agenten: "Agents", "des Agents" or "den Agent" read as English.
    for (const locale of ["de-DE", "de-CH"]) {
      for (const [key, message] of Object.entries(read(locale))) {
        expect(message, `${locale} ${key}`).not.toMatch(/\bAgents\b/);
        expect(message, `${locale} ${key}`).not.toMatch(/\b(des|eines|den|dem|einen|einem|jeden|keinen|beim|vom|zum) Agent\b/);
      }
    }
  });

  it("every translation is written for its market, not left in English", () => {
    for (const locale of LOCALES.filter((l) => !l.startsWith("en-"))) {
      const catalogue = read(locale);
      const same = keys.filter((key) => catalogue[key] === source[key]);
      // Words that are the same in the language (Offline, System, Ctrl, Notes, Dutch "Conflict in
      // {note}") are fine; whole sentences are not. Arguments aren't words.
      // A plural or select argument nests braces: it is stripped from the inside out, whole.
      const strip = (message: string): string => {
        const next = message.replace(/\{[^{}]*\}/g, "");
        return next === message ? message : strip(next);
      };
      const words = (message: string) => strip(message).split(/\s+/).filter((w) => w !== "").length;
      for (const key of same) expect(words(source[key] ?? ""), `${locale} ${key} is still English`).toBeLessThanOrEqual(2);
    }
  });

  it("every key is used by the app (a key the catalogue lacks fails the type check)", () => {
    // The desktop shell's own messages (R-3.6.139: `startFailure.*`, shown before any page exists)
    // are read by its Rust code, which build.rs gives them to. As with the TS tests, the Rust test
    // modules don't count: a key named only there is not read by the app.
    const shell = join(import.meta.dirname, "..", "..", "src-tauri", "src");
    const rust = readdirSync(shell, { withFileTypes: true, recursive: true })
      .filter((entry) => entry.isFile() && entry.name.endsWith(".rs"))
      .map((entry) => rustProduction(readFileSync(join(entry.parentPath, entry.name), "utf8")));
    const ts = productionSources(join(import.meta.dirname, "..")).map((path) => readFileSync(path, "utf8"));
    const code = [...ts, ...rust].join("\n");
    const unused = keys.filter((key) => !code.includes(`"${key}"`));
    expect(unused).toEqual([]);
  });
});
