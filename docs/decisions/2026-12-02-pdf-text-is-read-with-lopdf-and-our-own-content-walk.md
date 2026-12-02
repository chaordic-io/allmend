---
title: PDF text is read with lopdf and our own content walk
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [queries, ux]          # one or two of the spec's areas, e.g. invoicing
spec: ["3.2.3", "3.3", "3.6"]
tests:
  - crates/vault-core/src/pdf/tests.rs
  - crates/vault-core/src/session/tests/pdfs.rs
  - crates/vault-core/fuzz/fuzz_targets/pdf_page_loop.rs
  - crates/vault-core/fuzz/fuzz_targets/pdf_protocol_line.rs
  - crates/vault-cli/tests/pdf.rs
  - crates/vault-mcp/tests/mcp.rs
  - crates/pdf-wasm/src/lib.rs
  - crates/vault-wasm/js/test/wasm.test.ts
  - crates/vault-wasm/js/test/pdfCache.test.ts
  - app/src/core/pdfScan.test.ts
  - app/src/core/wasm.test.ts
  - app/src/shell/search/PdfSearch.test.tsx
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/pdf-search.md, accepted by the product owner for the pre-sync-server scope on
2026-12-01 ("Let's write it up, and add it to the scope of pre-sync server."). Its §2 named
`pdf-extract` (on lopdf) as the candidate and left the library, the memory-limit mechanism and the
web build's module layout to a spike (§6 step 1), with a stop point: no library reads the golden
corpus acceptably, or the web build grows by more than about 1 MB gzipped. The spike was run on
2026-12-02 in a scratch directory, outside the product code.

## Decision

- **lopdf 0.47.0** (MIT; `default-features = false`, `wasm_js` on wasm32) parses the document and
  decodes each font's codes to Unicode (ToUnicode maps, standard and `Differences` encodings);
  **our own walk of each page's content stream** (`vault_core::pdf::extract`, about 250 lines)
  turns `Tj`, `TJ`, `'` and `"` into text, a jump of the text position (`Td`, `TD`, `Tm`, `T*`)
  into a space or a line break, a `TJ` kerning step of at least 180/1000 em into a space, and
  follows form XObjects (`Do`) at most 8 deep and never into one it is already inside. Every
  stream it inflates is capped at 64 MiB (lopdf's `*_with_limit`). The text is NFKC-normalised
  (ligatures to letters), control characters become spaces, words one space apart, no empty
  lines. An encrypted document (lopdf's `is_encrypted`, its `encryption_state` after decrypting
  with an empty password, or an `/Encrypt` in the trailer) is not read.
- **The helper process** is the `allmend` binary's hidden `__extract-pdf`; a panic is caught per
  page (`catch_unwind`); the parent (`vault_core::pdf::runner`) enforces the time limits by
  killing it, reading its JSON lines on a thread with `recv_timeout`.
- **The memory limit** is a watchdog thread in the helper that reads its own resident memory every
  20 ms (`memory-stats` 1.2.0, MIT OR Apache-2.0: `/proc/self/statm` on Linux, `task_info` on
  macOS, `GetProcessMemoryInfo` on Windows; 340 lines; its only dependencies, `libc` 0.2 and
  `windows-sys` 0.52, are in the lockfile already) and ends the process with exit code 86 over the
  limit; the parent reads that code as `memory`. No `unsafe` in our code (`unsafe_code = "forbid"`),
  and one mechanism on every desktop OS.
- **The web build** runs the same extractor as its own WASM module, `crates/pdf-wasm`
  (wasm-bindgen; `--max-memory=536870912` through its `build.rs`), loaded only into the worker that
  reads PDFs (`app/src/core/pdfWorker.ts`), so the main module (vault-wasm) does not grow by the
  extractor and the memory cap applies to the extractor alone.
- **Fuzzing** with cargo-fuzz (libFuzzer, `libfuzzer-sys` 0.4, nightly) in
  `crates/vault-core/fuzz/`, outside the workspace (`make fuzz`); the same two properties run
  bounded in the gate as proptests. `flate2` (already in the lockfile) builds the hostile fixtures
  in `test-support`.

### Spike evidence (2026-12-02)

The golden corpus (16 files kept in `crates/vault-core/tests/pdf/` with their expected text, plus
generated fixtures): plain text over three pages; two columns; WinAnsi accents in a standard font
without a ToUnicode map; ligatures through `Differences`; a CID font (Identity-H) with a ToUnicode
map (German and Greek); the same without one; a scanned page (an image only); `TJ` kerning as word
gaps; the `'` and `"` operators; words placed by `Td` and `Tm` without spaces; text inside a form
XObject; a form that draws itself; Ghostscript's embedded subset font; encrypted with a user
password and with an owner password only; a truncated file; 1,000 pages; arrays nested 200,000
deep; a flate bomb inflating to 1 GiB; and a real paper's first 100 KB.

| Library | Text cases (of 13) | Hostile inputs | WASM, gzipped |
|---|---|---|---|
| pdf-extract 0.12.1 (lopdf 0.42) | 12: drops all text shown with `'` and `"` | stack overflow (process abort) on the self-drawing form; allocation abort on the flate bomb; panic on deep nesting; can't open the truncated file | 527 KB |
| lopdf 0.47.0 `extract_text` | 10: misses form XObject text, glues words placed by `Td`/`Tm`, keeps ligature glyphs | all ended cleanly (bomb: 300 MB peak, then an error) | 674 KB |
| **lopdf 0.47.0 + our walk (chosen)** | **13** | **all ended cleanly** (bomb: 90 MB peak, page empty, next page read) | **680 KB standalone; 709 KB as built (`pdf-wasm`)** |
| hayro-interpret 0.9.0 + a text device of ours | 13 with its embedded fonts and CMaps | all ended cleanly (bomb: 1 GB peak) | 1.60 MB (1.26 MB without CJK CMaps; 1.02 MB without fonts, which loses every unembedded standard font) |
| pdf_oxide 0.3.78 | 13, and the best recovery (truncated file, the partial real paper) | all ended cleanly | 2.21 MB, and `document.rs` alone is 34,498 lines |

- Same-module layout (§3.7 a's other option): vault-wasm grew from 2.17 MB to 2.76 MB gzipped
  (+591 KB) with the walk linked in; the separate module was chosen (above).
- `cargo deny check` with lopdf in the workspace: licences, bans and sources pass; five new crates
  in the lockfile (`lopdf`, `weezl`, `rangemap`, `ecb`, `cpubits`), all MIT or MIT/Apache-2.0;
  duplicate-version warnings 67 → 76 (`multiple-versions = "warn"`). Advisories failed before and
  after for one reason unrelated to PDFs: `sha2 0.11.2` had been yanked; the workspace now pins
  0.11.3.
- Opening the 1,000-page PDF: 3.4 ms, 10 MB peak resident memory (release build); every page read
  in 92 ms.
- The native binaries: the release `allmend` grew from 37.3 MB to 39.6 MB (+2.3 MB, unstripped,
  measured after the build); the desktop app ships that binary as its sidecar.
- Fuzzing after the build: `pdf_protocol_line` 4.36 million runs in 61 s and `pdf_page_loop`
  363,000 runs in 241 s (seeded with the corpus), no failure.
- Helper start on Linux: `allmend --version` (37 MB release binary) 2.4 ms median, 3.2 ms p95 over
  200 runs (`/bin/true`: 0.7 ms). macOS and Windows run the process tests in CI's matrix; their
  start cost is not measured here.

## Alternatives turned down

- **pdf-extract**, the proposal's candidate: loses text (the quote operators), aborts the process
  on two hostile inputs, pins lopdf five minor versions behind, and its repository has no LICENSE
  file (§2).
- **hayro**: the most robust interpreter and actively kept, but it needs its embedded fonts to
  emit glyphs for unembedded standard fonts, which puts the web module at 1.26–1.60 MB gzipped,
  over the stop point's budget.
- **pdf_oxide**: the best text, but 2.21 MB gzipped and a very large dependency (E6).
- **lopdf's own `extract_text`**: loses text inside form XObjects (common in generated PDFs) and
  glues words placed by position.
- **The extractor inside vault-wasm**: +591 KB for every web user, PDFs or not, and no memory cap
  of its own.
- **OS memory limits** (`RLIMIT_AS`, a Job Object): need `unsafe` FFI or another crate per OS, and
  `RLIMIT_AS` is not enforced on macOS (proposal §2).
- **Polling the helper's memory from the parent**: per-OS process inspection (`/proc`, `proc_pidinfo`,
  `OpenProcess`) through a larger crate (`sysinfo`); the helper's own watchdog needs one small crate.

## Tried and abandoned

- hayro without its embedded fonts (1.02 MB): no text at all for PDFs that name Helvetica or Times
  without embedding them, the commonest case of generated invoices.

## Conventions taken during the build

- The cache's folder `v1`, its JSON shape and `paths.json` (each path's size, times and identity
  and its hash) beside the entries; the switch in `.allmend/local/extract/settings.json`.
- The extractor's name in each entry is `lopdf 0.47.0 + allmend walk 2`: a change of either reads
  every PDF again. Walk 2 (review finding, 2026-12-02) keeps the font as part of the graphics
  state (ISO 32000-2, 8.4): `Q` restores the font current at its `q`, and a form XObject starts in
  its caller's font, so text in a form without its own `Tf` is no longer lost.
- One index document per page with text; a page without text is read but not indexed.
- The memory watchdog's exit code 86 and its 20 ms poll; the parent polls its stop flag every
  100 ms.
