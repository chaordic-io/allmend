// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, PdfNotRead, PdfStatus, RankedHit, SearchIndexStatus, VaultId, VaultScope } from "../../core/types";
import { PDF_PROGRESS_MS, pdfsPending, pdfsRead } from "../views/SearchSetting";
import en from "../../i18n/locales/en-US.json";
import { createFakeCore, emptySearchStatus, VAULT, type FakeInit } from "../../test/fakeCore";
import { present, ready, renderApp } from "../../test/render";

// R-3.2.48, R-3.6.54, R-3.6.55, R-3.6.135 (docs/proposals/pdf-search.md): PDF pages in search,
// the one field's Files group, the line while PDFs are read, and Settings → Search.

function fileHit(path: string, page: number, snippet: string, more: readonly number[] = []): RankedHit {
  const at = snippet.indexOf("zebra");
  const highlights = at < 0 ? [] : [{ start: at, end: at + 5 }];
  return { kind: "file", vault: VAULT.id, path: path as NotePath, line: 0, title: path.slice(path.lastIndexOf("/") + 1), snippet, highlights, score: 1, task: null, page, more_pages: more };
}

/** The PDFs a status counts as read, as the core counts them: done, or ended not readable. */
const readOf = (done: number, listed: readonly PdfNotRead[]) => done + listed.filter((n) => n.state !== "partial" && n.state !== "done").length;

function status(extra: Partial<SearchIndexStatus["pdfs"]> = {}, scanning = false): SearchIndexStatus {
  const base = emptySearchStatus(VAULT.id);
  const read = readOf(extra.done ?? 0, extra.not_read ?? []);
  return { ...base, notes: 12, tasks: 1, scanning, pdfs: { ...base.pdfs, read, ...extra } };
}

function setup(init: FakeInit = {}) {
  const core = createFakeCore({ vaults: [VAULT], ...init });
  renderApp({ core });
  return core;
}

const at = (hash: string) => {
  window.location.hash = hash;
};

/** Settings → Search open on a vault whose 3 PDFs are all read; its section. */
async function settingsAllRead() {
  at("#/settings");
  const core = setup({ searchStatus: { [VAULT.id]: status({ total: 3, done: 3 }) } });
  await ready();
  const section = await screen.findByRole("region", { name: en["settings.search"] });
  return { core, section };
}

describe("R-3.6.55, R-3.2.48: PDF pages on the search page", () => {
  it("lists a PDF's hit under Files with its mark, page, snippet and its other pages, each opening its page", async () => {
    at("#/search?q=zebra");
    const core = setup({ ranked: { zebra: [fileHit("docs/Contract.pdf", 3, "Page three: the zebra crossing contract.", [1, 7])] } });
    await ready();
    const files = await screen.findByRole("region", { name: en["search.kind.files"] });
    const link = within(files).getByRole("link", { name: /Contract\.pdf/ });
    expect(link).toHaveAttribute("href", "#/notes/docs/Contract.pdf?page=3");
    expect(link).toHaveTextContent(`${en["search.pdf"]}Contract.pdf`);
    expect(within(files).getByText(en["search.page"].replace("{page}", "3"))).toBeInTheDocument();
    expect(within(files).getByText("zebra").tagName).toBe("MARK");
    const more = within(files).getByRole("button", { name: "and 2 more pages" });
    expect(more).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(more);
    const pages = within(files).getByRole("list", { name: en["search.otherPages"].replace("{name}", "Contract.pdf") });
    expect(within(pages).getAllByRole("link").map((a) => [a.textContent, a.getAttribute("href")])).toEqual([
      ["Page 1", "#/notes/docs/Contract.pdf?page=1"],
      ["Page 7", "#/notes/docs/Contract.pdf?page=7"],
    ]);
    // The kind filter's Files asks the core for PDF pages only, and has no status choice.
    await userEvent.click(screen.getByRole("radio", { name: en["search.kind.files"] }));
    await waitFor(() => {
      expect(core.searched.at(-1)?.request).toMatchObject({ kind: "files", status: null });
    });
    expect(screen.queryByRole("radiogroup", { name: en["tasks.status.label"] })).toBeNull();
  });

  it("says, while PDFs are being read, that hits may be missing, linking to Settings", async () => {
    at("#/search?q=zebra");
    setup({ ranked: { zebra: [] }, searchStatus: { [VAULT.id]: status({ total: 212, done: 140, pending: 72 }, true) } });
    await ready();
    const line = await screen.findByRole("link", { name: "Still reading PDFs (140 of 212): some may be missing." });
    expect(line).toHaveAttribute("href", "#/settings");
  });

  it("says nothing of PDFs once they are all read", async () => {
    at("#/search?q=zebra");
    setup({ ranked: { zebra: [] }, searchStatus: { [VAULT.id]: status({ total: 2, done: 2 }) } });
    await ready();
    await screen.findByText(/No hits for/);
    expect(screen.queryByText(/Still reading PDFs/)).toBeNull();
  });
});

describe("R-3.2.48, R-3.6.55: an open search takes in PDFs as they are read", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  // Regression: the search ran again only on a change to the notes, so a search opened while a
  // PDF was still being read never showed its pages, though the line said all were read.
  it("searches again when more PDFs are read, so a page read after the search opened is found", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    at("#/search?q=zebra");
    const core = createFakeCore({ vaults: [VAULT], ranked: { zebra: [] } });
    const answers = [status({ total: 1, pending: 1 }, true), status({ total: 1, done: 1, pages: 3 })];
    let calls = 0;
    core.searchStatus = () => {
      const answer = answers[Math.min(calls, answers.length - 1)] ?? status();
      calls += 1;
      // The core read the PDF between the first answer and the second.
      if (calls === 2) core.data.ranked["zebra"] = [fileHit("Docs/contract.pdf", 3, "Page three: the zebra crossing clause")];
      return Promise.resolve([answer]);
    };
    renderApp({ core });
    await ready();
    await screen.findByRole("link", { name: "Still reading PDFs (0 of 1): some may be missing." });
    expect(screen.queryByRole("region", { name: en["search.kind.files"] })).toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(PDF_PROGRESS_MS);
    });
    const files = await screen.findByRole("region", { name: en["search.kind.files"] });
    expect(within(files).getByRole("link", { name: /contract\.pdf/ })).toHaveAttribute("href", "#/notes/Docs/contract.pdf?page=3");
    expect(screen.queryByText(/Still reading PDFs/)).toBeNull();
  });

  // Regression: the old scope's status counted as PDFs read once the new scope's arrived, so a
  // change of the Vault field ran the same ranked search twice.
  it("searches once when the Vault field changes, not again when the new scope's status arrives", async () => {
    const work = { ...VAULT, id: "v-work" as VaultId, name: "Work" };
    at("#/search?q=zebra");
    const core = createFakeCore({ vaults: [VAULT, work], ranked: { zebra: [] } });
    const asked: VaultScope[] = [];
    const statusOf = core.searchStatus.bind(core);
    core.searchStatus = async (scope, locale) => {
      const answer = await statusOf(scope, locale);
      asked.push(scope);
      return answer;
    };
    renderApp({ core });
    await ready();
    await waitFor(() => {
      expect(core.searched.at(-1)?.scope).toEqual({ kind: "all" });
      expect(asked).toHaveLength(2);
    });
    const before = core.searched.length;
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["search.vault"] }), "Work");
    await waitFor(() => {
      expect(asked.at(-1)).toEqual({ kind: "vault", vault: work.id });
    });
    // Let the new status settle into the page before counting.
    await act(async () => {
      await new Promise((done) => setTimeout(done, 50));
    });
    expect(core.searched.slice(before).map((s) => s.scope)).toEqual([{ kind: "vault", vault: work.id }]);
  });

  it("does not search again while the PDFs' progress stays the same", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    at("#/search?q=zebra");
    const core = createFakeCore({ vaults: [VAULT], ranked: { zebra: [] }, searchStatus: { [VAULT.id]: status({ total: 2, done: 1, pending: 1 }, true) } });
    renderApp({ core });
    await ready();
    await screen.findByRole("link", { name: "Still reading PDFs (1 of 2): some may be missing." });
    const before = core.searched.length;
    for (let i = 0; i < 3; i += 1)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(PDF_PROGRESS_MS);
      });
    expect(core.searched.length).toBe(before);
  });
});

describe("R-3.6.54: the one field's Files group", () => {
  it("lists up to three PDF hits after the tasks; Enter opens the PDF at its page", async () => {
    const core = setup({ ranked: { zebra: [fileHit("a.pdf", 2, "zebra"), fileHit("b.pdf", 1, "zebra"), fileHit("c.pdf", 4, "zebra"), fileHit("d.pdf", 1, "zebra")] } });
    await ready();
    fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true });
    const field = await screen.findByRole("combobox", { name: en["palette.title"] });
    await userEvent.type(field, "zebra");
    const files = await screen.findByRole("group", { name: en["search.kind.files"] });
    const rows = within(files).getAllByRole("option");
    expect(rows.map((r) => r.querySelector(".palette__hit-title")?.textContent)).toEqual(["a.pdf · Page 2", "b.pdf · Page 1", "c.pdf · Page 4"]);
    expect(core.searched.some((s) => s.request.kind === "files" && s.request.limit === 3)).toBe(true);
    await userEvent.click(present(rows[0]));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/a.pdf?page=2");
    });
  });
});

describe("R-3.6.135: Settings → Search", () => {
  it("shows the counts, the progress and the PDFs not fully read, each opening at its first skipped page", async () => {
    at("#/settings");
    setup({
      searchStatus: {
        [VAULT.id]: status(
          {
            total: 4,
            done: 1,
            partial: 1,
            skipped_pages: 2,
            not_read: [
              { path: "big/Manual.pdf" as NotePath, state: "partial", pages: 1000, read_to: 400, skipped: [{ page: 17, reason: "time" }, { page: 18, reason: "time" }] },
              { path: "Locked.pdf" as NotePath, state: "encrypted", pages: 0, read_to: 0, skipped: [] },
              // A page cut short by the text cap (review question delta1#3, assumed 2026-12-02).
              { path: "Flood.pdf" as NotePath, state: "done", pages: 9, read_to: 9, skipped: [{ page: 5, reason: "too-much-text" }] },
            ],
          },
          true,
        ),
      },
    });
    await ready();
    const section = await screen.findByRole("region", { name: en["settings.search"] });
    expect(within(section).getByText("Notes and tasks: 12 notes, 1 task.")).toBeInTheDocument();
    expect(within(section).getByText("PDFs: 2 of 4 read")).toBeInTheDocument();
    expect(within(section).getByRole("progressbar", { name: "PDFs: 2 of 4 read" })).toHaveAttribute("value", "2");
    expect(within(section).getByText("Pages 1–400 of 1,000 read, continuing · Pages 17 and 18 skipped: took too long")).toBeInTheDocument();
    expect(within(section).getByText(en["settings.search.encrypted"])).toBeInTheDocument();
    expect(within(section).getByRole("link", { name: "Open Manual.pdf" })).toHaveAttribute("href", "#/notes/big/Manual.pdf?page=17");
    expect(within(section).getByRole("link", { name: "Open Locked.pdf" })).toHaveAttribute("href", "#/notes/Locked.pdf");
    expect(within(section).getByText("Page 5 skipped: had too much text")).toBeInTheDocument();
    expect(within(section).getByRole("link", { name: "Open Flood.pdf" })).toHaveAttribute("href", "#/notes/Flood.pdf?page=5");
  });

  it("reads PDFs again after the confirmation, and has no switch: PDFs are always read (§Q8 (b))", async () => {
    const { core, section } = await settingsAllRead();
    expect(within(section).getByText("All 3 PDFs read.")).toBeInTheDocument();
    await userEvent.click(within(section).getByRole("button", { name: en["settings.search.readAgain"] }));
    const dialog = await screen.findByRole("dialog", { name: en["settings.search.readAgainTitle"] });
    expect(dialog).toHaveTextContent("The text read from this vault’s 3 PDFs is forgotten and read again in the background.");
    await userEvent.click(within(dialog).getByRole("button", { name: en["settings.search.readAgainConfirm"] }));
    await waitFor(() => {
      expect(core.pdfCalls).toEqual([{ vault: VAULT.id, again: true }]);
    });
    expect(within(section).queryByRole("checkbox")).toBeNull();
    expect(within(section).queryByText("Search inside PDFs")).toBeNull();
  });
});

describe("R-3.6.135: the status read again while PDFs are read", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  /** Settings open on a core whose searchStatus answers `answers` in turn (the last one again); `fail` rejects. */
  async function polled(answers: readonly (SearchIndexStatus | "fail")[]) {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    at("#/settings");
    const core = createFakeCore({ vaults: [VAULT] });
    let calls = 0;
    core.searchStatus = () => {
      const answer = answers[Math.min(calls, answers.length - 1)];
      calls += 1;
      return answer === "fail" ? Promise.reject(new Error("busy")) : Promise.resolve([answer ?? status()]);
    };
    const view = renderApp({ core });
    await ready();
    await screen.findByRole("region", { name: en["settings.search"] });
    return { calls: () => calls, view };
  }

  const advance = async () => {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(PDF_PROGRESS_MS);
    });
  };

  it("asks again every 2 seconds while PDFs are pending, updates the progress, and stops once all are read", async () => {
    const { calls } = await polled([status({ total: 4, done: 1, pending: 3 }, true), status({ total: 4, done: 3, pending: 1 }, true), status({ total: 4, done: 4 })]);
    const section = screen.getByRole("region", { name: en["settings.search"] });
    expect(within(section).getByText("PDFs: 1 of 4 read")).toBeInTheDocument();
    const first = calls();
    await advance();
    expect(calls()).toBe(first + 1);
    expect(await within(section).findByText("PDFs: 3 of 4 read")).toBeInTheDocument();
    await advance();
    expect(await within(section).findByText("All 4 PDFs read.")).toBeInTheDocument();
    const done = calls();
    await advance();
    await advance();
    expect(calls()).toBe(done);
  });

  it("stops asking when it is unmounted", async () => {
    const { calls, view } = await polled([status({ total: 4, done: 1, pending: 3 }, true)]);
    view.unmount();
    const before = calls();
    await advance();
    await advance();
    expect(calls()).toBe(before);
  });

  it("a failed read while PDFs are pending asks again on time, and the next one updates the progress", async () => {
    const { calls } = await polled([status({ total: 4, done: 1, pending: 3 }, true), "fail", status({ total: 4, done: 2, pending: 2 }, true)]);
    const section = screen.getByRole("region", { name: en["settings.search"] });
    const first = calls();
    await advance();
    expect(calls()).toBe(first + 1);
    await advance();
    expect(calls()).toBe(first + 2);
    expect(await within(section).findByText("PDFs: 2 of 4 read")).toBeInTheDocument();
  });
});

describe("R-3.6.135: what counts as read and pending", () => {
  const notRead = fc.record({
    path: fc.constant("a.pdf" as NotePath),
    state: fc.constantFrom("partial", "done", "encrypted", "unreadable", "too-large"),
    pages: fc.nat(10),
    read_to: fc.nat(10),
    skipped: fc.constant([]),
  }) as fc.Arbitrary<PdfNotRead>;
  /** A status as the core makes one: each PDF done, ended (in not_read), partial or pending. */
  const pdfStatus = fc.tuple(fc.nat(5), fc.array(notRead, { maxLength: 5 }), fc.nat(5)).map(([done, listed, pending]): PdfStatus => {
    const partial = listed.filter((n) => n.state === "partial").length;
    const doneListed = listed.filter((n) => n.state === "done").length;
    return { ...emptySearchStatus(VAULT.id).pdfs, total: done + listed.length + pending, done: done + doneListed, partial, pending, read: readOf(done + doneListed, listed), not_read: listed };
  });

  it("reads 0 to total PDFs, and is pending exactly when scanning or fewer are read than there are", () => {
    fc.assert(
      fc.property(pdfStatus, fc.boolean(), (pdfs, scanning) => {
        const read = pdfsRead(pdfs);
        expect(read).toBeGreaterThanOrEqual(0);
        expect(read).toBeLessThanOrEqual(pdfs.total);
        const s: SearchIndexStatus = { ...emptySearchStatus(VAULT.id), scanning, pdfs };
        expect(pdfsPending([s])).toBe(scanning || read < pdfs.total);
        expect(pdfsPending([])).toBe(false);
      }),
    );
  });
});

describe("R-3.6.135: a failure of Read PDFs again", () => {
  it("shows the error in the section and clears it on the next try that works", async () => {
    const { core, section } = await settingsAllRead();
    const readAgain = async () => {
      await userEvent.click(within(section).getByRole("button", { name: en["settings.search.readAgain"] }));
      const dialog = await screen.findByRole("dialog", { name: en["settings.search.readAgainTitle"] });
      await userEvent.click(within(dialog).getByRole("button", { name: en["settings.search.readAgainConfirm"] }));
    };
    core.failNext("readPdfsAgain", new CoreError("io", "disk full"));
    await readAgain();
    expect(await within(section).findByRole("alert")).toBeInTheDocument();
    await readAgain();
    await waitFor(() => {
      expect(core.pdfCalls).toEqual([{ vault: VAULT.id, again: true }]);
    });
    expect(within(section).queryByRole("alert")).toBeNull();
  });
});
