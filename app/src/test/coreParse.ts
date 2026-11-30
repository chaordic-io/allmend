// The real core for tests (R-3.6.49, R-3.7.12, R-3.6.85): vault-core's WASM build (`make wasm`,
// which the app's test targets run first), loaded once into the test process. The fake core
// answers `parseNote`, `captureDateOrder` and `contextText` with it, so editor tests style, continue lists and press
// toolbar buttons from the parse the app gets, and date fields read typed dates in the order the
// capture grammar has, never from a parse or a table the UI or a test makes up (E12).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import * as wasm from "@vault-wasm/pkg/vault_wasm.js";
import type { ContextTextCheck, DateOrder, NotePath, ParsedNote } from "../core/types";

let loaded = false;

/** vault-wasm, initialised. */
export function coreWasm(): typeof wasm {
  if (!loaded) {
    wasm.initSync({ module: readFileSync(join(import.meta.dirname, "../../../crates/vault-wasm/pkg/vault_wasm_bg.wasm")) });
    loaded = true;
  }
  return wasm;
}

/**
 * Loads the WASM in a browser, where there is no file system to read it from: the screenshot demo
 * (./demo/demo.tsx) calls it before it renders, as the web build loads its core.
 */
export async function loadCoreWasm(): Promise<void> {
  await wasm.default();
  loaded = true;
}

/** The core's parse of `text` as the note at `path`. */
export function coreParse(path: NotePath | string, text: string): ParsedNote {
  return coreWasm().parseNote(path, text) as ParsedNote;
}

/** The order the core's capture grammar for `locale` reads numeric dates in (R-3.7.12). */
export function coreDateOrder(locale: string): DateOrder {
  return coreWasm().captureDateOrder(locale) as DateOrder;
}

/** The core's verdict on a text for whoever works on a task (R-3.6.85). */
export function coreContextText(text: string): ContextTextCheck {
  return coreWasm().contextText(text) as ContextTextCheck;
}
