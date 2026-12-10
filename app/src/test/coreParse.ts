// SPDX-License-Identifier: AGPL-3.0-or-later
// The real core for tests (R-3.6.49, R-3.7.12, R-3.6.85): vault-core's WASM build (`make wasm`,
// which the app's test targets run first), loaded once into the test process. The fake core
// answers `parseNote`, `procedureCheck`, `editProcedure`, `editTable`, `newTable`, `captureDateOrder` and `contextText` with it, so editor tests style, continue lists and press
// toolbar buttons from the parse the app gets, and date fields read typed dates in the order the
// capture grammar has, never from a parse or a table the UI or a test makes up (E12).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import * as wasm from "@vault-wasm/pkg/vault_wasm.js";
import { toCoreError } from "../core/errors";
import type { ContextTextCheck, DateOrder, NotePath, ParsedNote, ProcedureCheck, ProcedureEdit, ProcedureOp, TableEdit, TableOp } from "../core/types";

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

/** The core's check of `text` as the procedure at `path` (R-3.10.52): null for no procedure. */
export function coreProcedureCheck(path: NotePath | string, text: string): ProcedureCheck | null {
  return coreWasm().procedureCheck(path, text) as ProcedureCheck | null;
}

/** The core's "/" procedure item on `text`, the cursor on `line` (R-3.10.53); a refusal thrown as the app's `CoreError`. */
export function coreEditProcedure(text: string, line: number, op: ProcedureOp): ProcedureEdit {
  return asCore(() => coreWasm().editProcedure(text, line, op) as ProcedureEdit);
}

/** The order the core's capture grammar for `locale` reads numeric dates in (R-3.7.12). */
export function coreDateOrder(locale: string): DateOrder {
  return coreWasm().captureDateOrder(locale) as DateOrder;
}

/** The core's answer, its refusal thrown as the `CoreError` the app's adapters make of it. */
function asCore<T>(value: () => T): T {
  try {
    return value();
  } catch (raw) {
    throw toCoreError(raw);
  }
}

/** The core's table op on the table at `tableLine` in `text` (R-3.1.69). */
export function coreEditTable(text: string, tableLine: number, op: TableOp): TableEdit {
  return asCore(() => coreWasm().editTable(text, tableLine, op) as TableEdit);
}

/** The core's new table of `columns` × `rows`, the header row counted (R-3.1.69). */
export function coreNewTable(columns: number, rows: number): string {
  return asCore(() => coreWasm().newTable(columns, rows));
}

/** The core's verdict on a text for whoever works on a task (R-3.6.85). */
export function coreContextText(text: string): ContextTextCheck {
  return coreWasm().contextText(text) as ContextTextCheck;
}
