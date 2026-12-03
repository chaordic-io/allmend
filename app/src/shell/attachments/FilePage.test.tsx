// SPDX-License-Identifier: AGPL-3.0-or-later
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { NotePath } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { createFakePlatform, renderApp } from "../../test/render";
import { blobUrls } from "../../test/setup";

// R-3.6.63: a PDF or an image from the notes tree opens as a page in the main area
// (docs/decisions/2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t.md).

/** pdf.js needs a worker and a canvas, which jsdom lacks: a stand-in records what is drawn. */
const pdf = vi.hoisted(() => ({ rendered: [] as number[], fail: false }));
vi.mock("./pdf", () => ({
  openPdf: () =>
    pdf.fail
      ? Promise.reject(new Error("broken"))
      : Promise.resolve({
          pages: 2,
          render: (page: number) => {
            pdf.rendered.push(page);
            return Promise.resolve();
          },
          destroy: () => undefined,
        }),
}));

const at = (hash: string) => {
  window.location.hash = hash;
};

function vaultWithFiles() {
  const core = createDemoCore({ conflicts: false });
  core.data.files = { "Work/report.pdf": new Uint8Array(2048), "Work/scan.png": new Uint8Array([0x89, 0x50]), "Work/data.csv": new Uint8Array([1]) };
  core.data.linkedFrom = { "Work/report.pdf": ["Landing page.md" as NotePath, "Gone.md" as NotePath] };
  return core;
}

describe("R-3.6.63: a file's page", () => {
  it("shows a PDF's pages, its folder and size, the notes linking to it, and opens it in the system viewer on desktop", async () => {
    pdf.rendered.length = 0;
    at("#/notes/Work/report.pdf");
    const platform = createFakePlatform();
    const opened: string[] = [];
    platform.openFile = (_vault, path) => {
      opened.push(path);
      return Promise.resolve();
    };
    renderApp({ core: vaultWithFiles(), platform });
    const page = await screen.findByRole("article", { name: "report.pdf" });
    expect(within(page).getByText("Work · 2 kB")).toBeInTheDocument();
    await waitFor(() => {
      expect(within(page).getAllByRole("img", { name: /^Page \d of 2$/ })).toHaveLength(2);
    });
    // Linked from: by title, each opening its note; a note the vault no longer lists by its file name.
    const links = within(page).getByRole("region", { name: en["file.linkedFrom"] });
    expect(await within(links).findByRole("link", { name: "Landing page" })).toHaveAttribute("href", "#/notes/Landing%20page.md");
    expect(within(links).getByRole("link", { name: "Gone.md" })).toBeInTheDocument();
    await userEvent.click(within(page).getByRole("button", { name: en["attach.openSystem"] }));
    expect(opened).toEqual(["Work/report.pdf"]);
  });

  it("shows an image through a blob: URL, and offers Download on the web", async () => {
    at("#/notes/Work/scan.png");
    renderApp({ core: vaultWithFiles(), platform: createFakePlatform("web") });
    const page = await screen.findByRole("article", { name: "scan.png" });
    const image = await within(page).findByRole("img", { name: "scan.png" });
    expect(image.getAttribute("src")).toMatch(/^blob:/);
    expect(blobUrls.created.get(image.getAttribute("src") ?? "")?.type).toBe("image/png");
    expect(within(page).getByText(en["file.noLinks"])).toBeInTheDocument();
    expect(within(page).getByRole("button", { name: en["attach.download"] })).toBeInTheDocument();
  });

  it("says a PDF that can't be read can't be shown, and a file that is gone isn't in the vault", async () => {
    pdf.fail = true;
    try {
      at("#/notes/Work/report.pdf");
      const view = renderApp({ core: vaultWithFiles() });
      expect(await screen.findByText(en["attach.unreadable"])).toBeInTheDocument();
      view.unmount();
      at("#/notes/Work/none.pdf");
      renderApp({ core: vaultWithFiles() });
      expect(await screen.findByText("none.pdf isn’t in this vault")).toBeInTheDocument();
    } finally {
      pdf.fail = false;
    }
  });

  it("shows any other file's name, size and open button, without a preview", async () => {
    at("#/notes/Work/data.csv");
    renderApp({ core: vaultWithFiles(), platform: createFakePlatform("web") });
    const page = await screen.findByRole("article", { name: "data.csv" });
    expect(within(page).getByText("Work · 1 byte")).toBeInTheDocument();
    expect(within(page).queryByRole("img")).toBeNull();
  });

  it("is not a note: the page is not remembered in Recent (assumed 2026-11-28)", async () => {
    at("#/notes/Work/report.pdf");
    renderApp({ core: vaultWithFiles() });
    await screen.findByRole("article", { name: "report.pdf" });
    expect(window.localStorage.getItem("recent-notes")).toBeNull();
    // A note is remembered.
    at("#/notes/Landing%20page.md");
    await waitFor(() => {
      expect(window.localStorage.getItem("recent-notes")).toContain("Landing page.md");
    });
  });

  it("asks the core for this file alone, not for every file and note in the vault", async () => {
    // Regression: the page listed every attachment (one storage call each) and every note on
    // each change, to show one file.
    at("#/notes/Work/report.pdf");
    const core = vaultWithFiles();
    const everyFile = vi.spyOn(core, "listAttachments");
    const fileInfo = vi.spyOn(core, "fileInfo");
    renderApp({ core });
    const page = await screen.findByRole("article", { name: "report.pdf" });
    expect(await within(page).findByRole("link", { name: "Landing page" })).toBeInTheDocument();
    expect(fileInfo).toHaveBeenCalledWith(expect.anything(), "Work/report.pdf");
    expect(everyFile).not.toHaveBeenCalled();
  });

  it("says a file at the top level is there", async () => {
    at("#/notes/top.bin");
    const core = vaultWithFiles();
    core.data.files = { ...core.data.files, "top.bin": new Uint8Array(3) };
    renderApp({ core, platform: createFakePlatform("web") });
    const page = await screen.findByRole("article", { name: "top.bin" });
    expect(within(page).getByText(`${en["notes.topLevel"]} · 3 byte`)).toBeInTheDocument();
  });
});
