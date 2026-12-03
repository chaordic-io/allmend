// SPDX-License-Identifier: AGPL-3.0-or-later
// Highlighting a fenced code block's own language in the live preview (R-3.6.53). The block, its
// fences and its info string are the core's parse (E12); only the code inside is read here, by
// CodeMirror's parser for the language the info string names. Each language's parser is loaded
// only when a note shows a block in it, so the editor's first load stays as it was.
import type { Parser } from "@lezer/common";
import { classHighlighter, highlightCode } from "@lezer/highlight";

type Loader = () => Promise<Parser>;

const javascript = (config: { jsx?: boolean; typescript?: boolean }): Loader => async () => (await import("@codemirror/lang-javascript")).javascript(config).language.parser;
const shell: Loader = async () => {
  const [{ StreamLanguage }, { shell: mode }] = await Promise.all([import("@codemirror/language"), import("@codemirror/legacy-modes/mode/shell")]);
  return StreamLanguage.define(mode).parser;
};

/** The languages highlighted, by the info string's first word (lower case), with common aliases. */
const LANGUAGES: Readonly<Record<string, Loader>> = {
  js: javascript({}),
  javascript: javascript({}),
  mjs: javascript({}),
  jsx: javascript({ jsx: true }),
  ts: javascript({ typescript: true }),
  typescript: javascript({ typescript: true }),
  tsx: javascript({ jsx: true, typescript: true }),
  json: async () => (await import("@codemirror/lang-json")).json().language.parser,
  py: async () => (await import("@codemirror/lang-python")).python().language.parser,
  python: async () => (await import("@codemirror/lang-python")).python().language.parser,
  rs: async () => (await import("@codemirror/lang-rust")).rust().language.parser,
  rust: async () => (await import("@codemirror/lang-rust")).rust().language.parser,
  css: async () => (await import("@codemirror/lang-css")).css().language.parser,
  html: async () => (await import("@codemirror/lang-html")).html().language.parser,
  xml: async () => (await import("@codemirror/lang-xml")).xml().language.parser,
  svg: async () => (await import("@codemirror/lang-xml")).xml().language.parser,
  sql: async () => (await import("@codemirror/lang-sql")).sql().language.parser,
  yaml: async () => (await import("@codemirror/lang-yaml")).yaml().language.parser,
  yml: async () => (await import("@codemirror/lang-yaml")).yaml().language.parser,
  go: async () => (await import("@codemirror/lang-go")).go().language.parser,
  java: async () => (await import("@codemirror/lang-java")).java().language.parser,
  c: async () => (await import("@codemirror/lang-cpp")).cpp().language.parser,
  cpp: async () => (await import("@codemirror/lang-cpp")).cpp().language.parser,
  "c++": async () => (await import("@codemirror/lang-cpp")).cpp().language.parser,
  sh: shell,
  bash: shell,
  shell,
  zsh: shell,
};

/** An info string's first word, as written; null when it has none. The one reader of it. */
export function firstWord(info: string | null): string | null {
  const word = info?.trim().split(/\s+/)[0] ?? "";
  return word === "" ? null : word;
}

/**
 * The language a block's info string names: its first word, lower case; null when it has none.
 * `mermaid` written in another case stays as written: only `mermaid` makes a diagram (R-3.6.48),
 * so the picker shows the word as written and picking Mermaid rewrites it.
 */
export function languageOf(info: string | null): string | null {
  const word = firstWord(info);
  const lower = word?.toLowerCase() ?? null;
  return lower === "mermaid" ? word : lower;
}

/** The word the language picker shows for a language written another way (`ts` is TypeScript). */
const CANONICAL: Readonly<Record<string, string>> = { js: "javascript", mjs: "javascript", ts: "typescript", py: "python", rs: "rust", yml: "yaml", "c++": "cpp", sh: "bash", shell: "bash", zsh: "bash", svg: "xml" };

/** The picker's choice for a block's language: its own word, or the word it is another way of writing. */
export function pickerChoice(language: string | null): string {
  if (language === null) return "";
  return Object.hasOwn(CANONICAL, language) ? (CANONICAL[language] ?? language) : language;
}

/** Whether `language` is one the preview highlights. */
export function highlighted(language: string | null): boolean {
  return language !== null && Object.hasOwn(LANGUAGES, language);
}

/** One run of the code with the highlighter's classes (`tok-keyword`…); empty for plain text. */
export interface CodeRun {
  readonly text: string;
  readonly cls: string;
}

const parsers = new Map<string, Promise<Parser>>();

/**
 * The code in runs, highlighted for `language`; null for a language not highlighted (or whose
 * parser failed to load: the block then shows as plain code).
 */
export async function highlightRuns(code: string, language: string | null): Promise<readonly CodeRun[] | null> {
  if (language === null || !highlighted(language)) return null;
  const load = LANGUAGES[language];
  let parser = parsers.get(language);
  if (parser === undefined && load !== undefined) {
    parser = load();
    parsers.set(language, parser);
  }
  if (parser === undefined) return null;
  let loaded: Parser;
  try {
    loaded = await parser;
  } catch {
    parsers.delete(language);
    return null;
  }
  const runs: CodeRun[] = [];
  highlightCode(
    code,
    loaded.parse(code),
    classHighlighter,
    (text, cls) => {
      runs.push({ text, cls });
    },
    () => {
      runs.push({ text: "\n", cls: "" });
    },
  );
  return runs;
}

/**
 * The code block language picker's choices besides "Plain text" (R-3.6.53): each highlighted
 * language once, by the word written into the fence, and Mermaid, which draws the block as a
 * diagram (R-3.6.48). The names are the languages' own, the same in every locale.
 */
export const CODE_LANGUAGES: readonly (readonly [string, string])[] = [
  ["bash", "Bash"],
  ["c", "C"],
  ["cpp", "C++"],
  ["css", "CSS"],
  ["go", "Go"],
  ["html", "HTML"],
  ["java", "Java"],
  ["javascript", "JavaScript"],
  ["json", "JSON"],
  ["mermaid", "Mermaid"],
  ["python", "Python"],
  ["rust", "Rust"],
  ["sql", "SQL"],
  ["typescript", "TypeScript"],
  ["xml", "XML"],
  ["yaml", "YAML"],
];
