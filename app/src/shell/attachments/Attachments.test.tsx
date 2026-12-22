// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { passTime } from "../../test/settle";
import { CoreProvider } from "../../core/CoreProvider";
import type { NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createFakeCore, detailOf, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { appStateOf, createFakePlatform, present } from "../../test/render";
import { AppStateProvider } from "../AppState";
import { TaskAttached } from "../tasks/TaskAttached";
import { blobUrls } from "../../test/setup";
import { ToastProvider } from "../Toast";
import { AttachmentEmbed, DOWNLOAD_URL_MS, FileCard, InPrint, PdfCard, PdfPages, PdfViewer, type RemoteLoads } from "./Attachments";
import type { PdfDocument } from "./pdf";

/** pdf.js needs a worker and a canvas, which jsdom lacks: a stand-in records what is drawn. */
const pdf = vi.hoisted(() => ({ opened: [] as Uint8Array[], rendered: [] as { page: number; width: number }[], destroyed: 0, fail: false, pages: 3, shapes: [] as number[], hold: null as Promise<void> | null, blank: false }));
vi.mock("./pdf", () => ({
  openPdf: (bytes: Uint8Array): Promise<PdfDocument> => {
    pdf.opened.push(bytes);
    if (pdf.fail) return Promise.reject(new Error("broken PDF"));
    return Promise.resolve({
      pages: pdf.pages,
      render: (page: number, canvas: HTMLCanvasElement, width: number) => {
        pdf.rendered.push({ page, width });
        // A drawing that gives the canvas no size leaves the page at the shape it was given.
        if (pdf.blank) {
          canvas.width = 0;
          canvas.height = 0;
        }
        return Promise.resolve();
      },
      // A landscape page 1, the others portrait: read without drawing.
      aspect: async (page: number) => {
        pdf.shapes.push(page);
        // While `hold` is pending, the shapes are still being read.
        if (pdf.hold !== null) await pdf.hold;
        return page === 1 ? 2 : 0.5;
      },
      destroy: () => {
        pdf.destroyed += 1;
      },
    });
  },
}));

const vault = "v-personal" as VaultId;
const note = "Inbox.md" as NotePath;
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
/** A malicious SVG: a script, an event handler and external references. */
const EVIL_SVG = new TextEncoder().encode(
  `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" onload="window.__pwned=1"><script>window.__pwned=2</script><image href="https://evil.example/x.png"/><use xlink:href="https://evil.example/s.svg#a"/></svg>`,
);

beforeEach(() => {
  pdf.opened.length = 0;
  pdf.rendered.length = 0;
  pdf.destroyed = 0;
  pdf.fail = false;
  pdf.pages = 3;
  pdf.shapes.length = 0;
  pdf.hold = null;
  pdf.blank = false;
});

function setup(kind: "desktop" | "web" = "desktop", files: Record<string, Uint8Array> = {}, links: Record<string, { file: NotePath }> = {}) {
  const core = createFakeCore({ files, links });
  const platform = createFakePlatform(kind);
  const opened: string[] = [];
  if (kind === "desktop")
    platform.openFile = (_vault, path) => {
      opened.push(path);
      return Promise.resolve();
    };
  const wrap = (children: ReactNode) => (
    <IntlProvider locale="en-US" messages={en}>
      <CoreProvider core={core}>
        <PlatformProvider platform={platform}>
          <ToastProvider>{children}</ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );
  return { core, platform, opened, wrap };
}

const embed = (target: string) => ({ kind: "embed", syntax: "wiki", target }) as const;

describe("R-3.6.36: embedded images", () => {
  it("shows an image from a blob: URL of its bytes, with the alt text, and revokes the URL when it goes", async () => {
    const { wrap } = setup("desktop", { "attachments/cat.png": PNG }, { [`${vault}|${note}|attachments/cat.png`]: { file: "attachments/cat.png" as NotePath } });
    const view = render(wrap(<AttachmentEmbed vault={vault} from={note} link={embed("attachments/cat.png")} alt="A cat" onOpenPdf={() => undefined} />));
    const img = await screen.findByRole("img", { name: "A cat" });
    const src = img.getAttribute("src") ?? "";
    expect(src).toMatch(/^blob:/);
    const blob = blobUrls.created.get(src);
    expect(blob?.type).toBe("image/png");
    expect(new Uint8Array(await present(blob).arrayBuffer())).toEqual(new Uint8Array(PNG));
    expect(blobUrls.revoked.has(src)).toBe(false);
    view.unmount();
    expect(blobUrls.revoked.has(src)).toBe(true);
  });

  it("shows an image the platform can't decode as a file card", async () => {
    const { wrap } = setup("desktop", { "attachments/a.heic": PNG }, { [`${vault}|${note}|a.heic`]: { file: "attachments/a.heic" as NotePath } });
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={embed("a.heic")} alt="a.heic" onOpenPdf={() => undefined} />));
    const img = await screen.findByRole("img", { name: "a.heic" });
    act(() => {
      img.dispatchEvent(new Event("error"));
    });
    expect(await screen.findByRole("button", { name: "Open a.heic" })).toBeInTheDocument();
  });

  it("R-3.6.40: shows a malicious SVG only as an <img> of a blob: URL: nothing of it enters the page, nothing is fetched", async () => {
    const fetchSpy = vi.fn();
    vi.stubGlobal("fetch", fetchSpy);
    const { wrap } = setup("desktop", { "attachments/evil.svg": EVIL_SVG }, { [`${vault}|${note}|evil.svg`]: { file: "attachments/evil.svg" as NotePath } });
    const view = render(wrap(<AttachmentEmbed vault={vault} from={note} link={embed("evil.svg")} alt="evil" onOpenPdf={() => undefined} />));
    const img = await screen.findByRole("img", { name: "evil" });
    expect(img.tagName).toBe("IMG");
    expect(blobUrls.created.get(img.getAttribute("src") ?? "")?.type).toBe("image/svg+xml");
    expect(view.container.querySelector("svg script, script, image, use, [onload]")).toBeNull();
    expect(view.container.innerHTML).not.toContain("evil.example");
    expect((window as { __pwned?: number }).__pwned).toBeUndefined();
    expect(fetchSpy).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });

  it("says when the embedded file isn't in the vault", async () => {
    const { wrap } = setup();
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={embed("attachments/gone.png")} alt="gone" onOpenPdf={() => undefined} />));
    expect(await screen.findByText("gone.png isn’t in this vault")).toBeInTheDocument();
  });
});

describe("R-3.6.36: file cards", () => {
  it("shows the name and size, and opens the file in the system app on desktop", async () => {
    const { wrap, opened } = setup("desktop", { "attachments/data.csv": new Uint8Array(2048) });
    render(wrap(<FileCard vault={vault} path={"attachments/data.csv" as NotePath} />));
    const card = screen.getByRole("button", { name: "Open data.csv" });
    expect(await screen.findByText("2 kB")).toBeInTheDocument();
    await userEvent.click(card);
    expect(opened).toEqual(["attachments/data.csv"]);
  });

  it("downloads the file on the web", async () => {
    // The clock moves only through passTime (src/test/settle.ts, task app-sync/19).
    vi.useFakeTimers();
    try {
      const { wrap } = setup("web", { "attachments/data.csv": new Uint8Array([1, 2, 3]) });
      const clicked: { href: string; download: string }[] = [];
      vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
        clicked.push({ href: this.href, download: this.download });
      });
      render(wrap(<FileCard vault={vault} path={"attachments/data.csv" as NotePath} />));
      await passTime(0);
      fireEvent.click(screen.getByRole("button", { name: "Open data.csv" }));
      await passTime(0);
      expect(clicked).toHaveLength(1);
      expect(clicked[0]?.download).toBe("data.csv");
      const url = clicked[0]?.href ?? "";
      // The URL is revoked, but only once a browser that fetches it after the click has had it.
      await passTime(DOWNLOAD_URL_MS - 1);
      expect(blobUrls.revoked.has(url)).toBe(false);
      await passTime(1);
      expect(blobUrls.revoked.has(url)).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it("says why a file couldn't be opened", async () => {
    const { wrap, platform } = setup("desktop", { "attachments/x.bin": new Uint8Array(1) });
    platform.openFile = () => Promise.reject(Object.assign(new Error("refused"), { code: "invalid" }));
    render(wrap(<FileCard vault={vault} path={"attachments/x.bin" as NotePath} />));
    await userEvent.click(screen.getByRole("button", { name: "Open x.bin" }));
    expect(await screen.findByText(/^Couldn’t open x\.bin\./)).toBeInTheDocument();
  });
});

describe("R-3.6.37: PDF previews", () => {
  const files = { "attachments/r.pdf": new Uint8Array([0x25, 0x50, 0x44, 0x46]) };

  it("shows a card with the first page, the name and the page count, and opens the viewer on click", async () => {
    const { wrap } = setup("desktop", files);
    const onOpen = vi.fn();
    render(wrap(<PdfCard vault={vault} path={"attachments/r.pdf" as NotePath} onOpen={onOpen} />));
    expect(await screen.findByText("3 pages")).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "Page 1 of 3" })).toBeInTheDocument();
    await waitFor(() => {
      expect(pdf.rendered).toEqual([{ page: 1, width: 120 }]);
    });
    await userEvent.click(screen.getByRole("button", { name: "Open r.pdf" }));
    expect(onOpen).toHaveBeenCalledWith("attachments/r.pdf");
  });

  it("draws the card at once in the print view, where nothing scrolls into view, loading until drawn", async () => {
    // R-3.6.52. Regression: the print view is never on screen, so the observer never fired and
    // the printed card said "Loading…".
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        observe() {
          return undefined;
        }
        disconnect() {
          return undefined;
        }
      },
    );
    const { wrap } = setup("desktop", files);
    const view = render(
      wrap(
        <InPrint.Provider value={true}>
          <PdfCard vault={vault} path={"attachments/r.pdf" as NotePath} onOpen={() => undefined} />
        </InPrint.Provider>,
      ),
    );
    // A print waits for what is loading (printing.ts `settle`).
    expect(view.container.querySelector('[class*="--loading"]')).not.toBeNull();
    expect(await screen.findByText("3 pages")).toBeInTheDocument();
    await waitFor(() => {
      expect(pdf.rendered).toEqual([{ page: 1, width: 120 }]);
    });
    await waitFor(() => {
      expect(view.container.querySelector('[class*="--loading"]')).toBeNull();
    });
    vi.unstubAllGlobals();
  });

  it("prints a remote image as loaded in the editor, and one never loaded without its Load button", () => {
    const { wrap } = setup("web");
    const url = "https://example.com/chart.png";
    const loads: RemoteLoads = new Map([[url, "direct"]]);
    const link = { kind: "external", syntax: "markdown", target: url } as const;
    const loaded = render(wrap(<InPrint.Provider value={true}><AttachmentEmbed vault={vault} from={note} link={link} alt="chart" onOpenPdf={() => undefined} remote={loads} /></InPrint.Provider>));
    expect(screen.getByRole("img", { name: "chart" })).toHaveAttribute("src", url);
    loaded.unmount();
    render(wrap(<InPrint.Provider value={true}><AttachmentEmbed vault={vault} from={note} link={link} alt="chart" onOpenPdf={() => undefined} /></InPrint.Provider>));
    expect(screen.getByRole("link", { name: "Image from example.com (not loaded)" })).toBeInTheDocument();
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("opens the PDF only once the card scrolls into view", async () => {
    const observers: { callback: IntersectionObserverCallback; disconnected: boolean }[] = [];
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        readonly entry: { callback: IntersectionObserverCallback; disconnected: boolean };
        constructor(callback: IntersectionObserverCallback) {
          this.entry = { callback, disconnected: false };
          observers.push(this.entry);
        }
        observe() {
          return undefined;
        }
        disconnect() {
          this.entry.disconnected = true;
        }
      },
    );
    const { wrap } = setup("desktop", files);
    const view = render(wrap(<PdfCard vault={vault} path={"attachments/r.pdf" as NotePath} onOpen={() => undefined} />));
    await act(() => Promise.resolve());
    expect(pdf.opened).toHaveLength(0);
    act(() => {
      observers[0]?.callback([{ isIntersecting: true } as IntersectionObserverEntry], {} as IntersectionObserver);
    });
    expect(await screen.findByText("3 pages")).toBeInTheDocument();
    expect(pdf.opened).toHaveLength(1);
    view.unmount();
    expect(pdf.destroyed).toBe(1);
    vi.unstubAllGlobals();
  });

  it("says when a PDF can't be shown", async () => {
    pdf.fail = true;
    const { wrap } = setup("desktop", files);
    render(wrap(<PdfCard vault={vault} path={"attachments/r.pdf" as NotePath} onOpen={() => undefined} />));
    expect(await screen.findByText(en["attach.unreadable"])).toBeInTheDocument();
  });

  it("shows every page in the viewer, with Open in system viewer on desktop", async () => {
    const { wrap, opened } = setup("desktop", files);
    const onClose = vi.fn();
    render(wrap(<PdfViewer vault={vault} path={"attachments/r.pdf" as NotePath} onClose={onClose} />));
    expect(screen.getByRole("dialog", { name: "r.pdf" })).toBeInTheDocument();
    expect(await screen.findByRole("img", { name: "Page 3 of 3" })).toBeInTheDocument();
    await waitFor(() => {
      expect(pdf.rendered.map((r) => r.page).sort()).toEqual([1, 2, 3]);
    });
    await userEvent.click(screen.getByRole("button", { name: en["attach.openSystem"] }));
    expect(opened).toEqual(["attachments/r.pdf"]);
    await userEvent.click(screen.getByRole("button", { name: en["attach.close"] }));
    expect(onClose).toHaveBeenCalled();
  });

  it("offers Download in the viewer on the web", async () => {
    const { wrap } = setup("web", files);
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => undefined);
    render(wrap(<PdfViewer vault={vault} path={"attachments/r.pdf" as NotePath} onClose={() => undefined} />));
    expect(screen.queryByRole("button", { name: en["attach.openSystem"] })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: en["attach.download"] }));
    await waitFor(() => {
      expect([...blobUrls.created.values()].some((b) => b.type === "application/pdf")).toBe(true);
    });
  });

  it("shows an embedded PDF as its card", async () => {
    const { wrap } = setup("desktop", files, { [`${vault}|${note}|r.pdf`]: { file: "attachments/r.pdf" as NotePath } });
    const onOpenPdf = vi.fn();
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={embed("r.pdf")} alt="r.pdf" onOpenPdf={onOpenPdf} />));
    await userEvent.click(await screen.findByRole("button", { name: "Open r.pdf" }));
    expect(onOpenPdf).toHaveBeenCalledWith("attachments/r.pdf");
  });
});

/** An IntersectionObserver whose entries the test reports, by observed element. */
function stubIntersections() {
  const observers: { callback: IntersectionObserverCallback; element: Element | null; disconnected: boolean; options: IntersectionObserverInit | undefined }[] = [];
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      readonly entry: { callback: IntersectionObserverCallback; element: Element | null; disconnected: boolean; options: IntersectionObserverInit | undefined };
      constructor(callback: IntersectionObserverCallback, options?: IntersectionObserverInit) {
        this.entry = { callback, element: null, disconnected: false, options };
        observers.push(this.entry);
      }
      observe(element: Element) {
        this.entry.element = element;
      }
      disconnect() {
        this.entry.disconnected = true;
      }
    },
  );
  const report = (element: Element, isIntersecting: boolean) => {
    act(() => {
      for (const o of observers.filter((o) => o.element === element && !o.disconnected)) o.callback([{ isIntersecting } as IntersectionObserverEntry], {} as IntersectionObserver);
    });
  };
  return { observers, report };
}

describe("R-3.6.37: PDF memory", () => {
  const files = { "attachments/r.pdf": new Uint8Array([0x25, 0x50, 0x44, 0x46]) };

  it("a card closes its document once the first page is drawn, keeping the page and the count", async () => {
    const { wrap } = setup("desktop", files);
    const view = render(wrap(<PdfCard vault={vault} path={"attachments/r.pdf" as NotePath} onOpen={() => undefined} />));
    expect(await screen.findByText("3 pages")).toBeInTheDocument();
    await waitFor(() => {
      expect(pdf.destroyed).toBe(1);
    });
    expect(pdf.rendered).toEqual([{ page: 1, width: 120 }]);
    expect(screen.getByRole("img", { name: "Page 1 of 3" })).toBeInTheDocument();
    view.unmount();
    expect(pdf.destroyed).toBe(1);
  });

  it("the viewer's pages are watched within the scrolling viewer, a screen ahead", async () => {
    // Regression: with the viewport as root, the viewer's own scrolling clipped every page, so
    // none was drawn ahead and each was let go the moment it scrolled out.
    const { observers } = stubIntersections();
    const { wrap } = setup("desktop", files);
    const view = render(wrap(<PdfViewer vault={vault} path={"attachments/r.pdf" as NotePath} onClose={() => undefined} />));
    const first = await screen.findByRole("img", { name: "Page 1 of 3" });
    const watched = observers.find((o) => o.element === first);
    expect(watched?.options?.root).toBe(first.closest(".pdf-viewer"));
    expect(watched?.options?.root).not.toBeNull();
    expect(watched?.options?.rootMargin).toBe("100% 0px");
    view.unmount();
    vi.unstubAllGlobals();
  });

  it("the viewer lets a page far out of view go, and draws it again when it comes back", async () => {
    const { report } = stubIntersections();
    const { wrap } = setup("desktop", files);
    const view = render(wrap(<PdfViewer vault={vault} path={"attachments/r.pdf" as NotePath} onClose={() => undefined} />));
    const first = await screen.findByRole("img", { name: "Page 1 of 3" });
    expect(pdf.rendered).toEqual([]);
    report(first, true);
    await waitFor(() => {
      expect(pdf.rendered.map((r) => r.page)).toEqual([1]);
    });
    const canvas = first as HTMLCanvasElement;
    // The page's shape as drawn (the stand-in leaves jsdom's 300 × 150 canvas).
    const shape = canvas.style.aspectRatio;
    expect(shape).toBe("2 / 1");
    report(first, false);
    expect([canvas.width, canvas.height]).toEqual([0, 0]);
    // Its place keeps that shape meanwhile.
    expect(canvas.style.aspectRatio).toBe(shape);
    report(first, true);
    await waitFor(() => {
      expect(pdf.rendered.map((r) => r.page)).toEqual([1, 1]);
    });
    view.unmount();
    vi.unstubAllGlobals();
  });
});

describe("R-3.6.36: file sizes", () => {
  it("cards share one listing of the vault per revision", async () => {
    const { wrap, core } = setup("desktop", { "attachments/a.csv": new Uint8Array(10), "attachments/b.csv": new Uint8Array(2048), "attachments/c.csv": new Uint8Array(3) });
    const list = vi.spyOn(core, "listAttachments");
    const paths = ["attachments/a.csv", "attachments/b.csv", "attachments/c.csv"] as NotePath[];
    const view = render(wrap(<>{paths.map((p) => <FileCard key={p} vault={vault} path={p} />)}</>));
    expect(await screen.findByText("2 kB")).toBeInTheDocument();
    expect(list).toHaveBeenCalledTimes(1);
    // A file no note links to yet (an embed just inserted, not saved) has its size too.
    expect(list).toHaveBeenCalledWith(vault);
    // A new revision asks once more, for every card again.
    core.data.files["attachments/b.csv"] = new Uint8Array(4096);
    view.rerender(wrap(<>{paths.map((p) => <FileCard key={p} vault={vault} path={p} revision={1} />)}</>));
    expect(await screen.findByText("4 kB")).toBeInTheDocument();
    expect(list).toHaveBeenCalledTimes(2);
  });

  it("a file attached after the note's listing shows its size, with no new revision", async () => {
    const { wrap, core } = setup("desktop", { "attachments/a.csv": new Uint8Array(10) });
    const list = vi.spyOn(core, "listAttachments");
    const a = "attachments/a.csv" as NotePath;
    const view = render(wrap(<FileCard vault={vault} path={a} />));
    expect(await screen.findByText("10 byte")).toBeInTheDocument();
    expect(list).toHaveBeenCalledTimes(1);
    // Attaching changes no revision: the new card's file is not in the kept listing.
    const b = await core.addAttachment(vault, note, "b.csv", new Uint8Array(2048));
    view.rerender(
      wrap(
        <>
          <FileCard vault={vault} path={a} />
          <FileCard vault={vault} path={b.path} />
        </>,
      ),
    );
    expect(await screen.findByText("2 kB")).toBeInTheDocument();
    expect(list).toHaveBeenCalledTimes(2);
    // A file that is truly missing asks only once more, not on every render.
    const gone = "attachments/gone.csv" as NotePath;
    view.rerender(
      wrap(
        <>
          <FileCard vault={vault} path={a} />
          <FileCard vault={vault} path={b.path} />
          <FileCard vault={vault} path={gone} />
        </>,
      ),
    );
    await waitFor(() => {
      expect(list).toHaveBeenCalledTimes(3);
    });
    view.rerender(
      wrap(
        <>
          <FileCard vault={vault} path={gone} />
          <FileCard vault={vault} path={a} />
        </>,
      ),
    );
    await act(() => Promise.resolve());
    expect(list).toHaveBeenCalledTimes(3);
  });

  it("an embed missing when shown appears once the vault changes with its file", async () => {
    const { wrap, core } = setup();
    const link = embed("attachments/late.png");
    const view = render(wrap(<AttachmentEmbed vault={vault} from={note} link={link} alt="late" onOpenPdf={() => undefined} revision={0} />));
    expect(await screen.findByText("late.png isn’t in this vault")).toBeInTheDocument();
    // The file is synced in after its note.
    core.data.files["attachments/late.png"] = PNG;
    core.data.links[`${vault}|${note}|attachments/late.png`] = { file: "attachments/late.png" as NotePath };
    view.rerender(wrap(<AttachmentEmbed vault={vault} from={note} link={link} alt="late" onOpenPdf={() => undefined} revision={1} />));
    expect(await screen.findByRole("img", { name: "late" })).toBeInTheDocument();
    // Once found, a further change reads nothing again.
    const read = vi.spyOn(core, "readFile");
    view.rerender(wrap(<AttachmentEmbed vault={vault} from={note} link={link} alt="late" onOpenPdf={() => undefined} revision={2} />));
    await act(() => Promise.resolve());
    expect(read).not.toHaveBeenCalled();
  });
});

describe("R-3.6.39: a task's attachments", () => {
  it("opens a PDF in the viewer and any other file as its card would", async () => {
    // The opened task's attached cards (decision
    // 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list), which replaced the list.
    const { wrap, opened }: { wrap: (c: ReactNode) => ReactNode; opened: string[]; core: FakeCore } = setup("desktop");
    const onOpenPdf = vi.fn();
    const row = task("Pay the rent");
    const detail = detailOf(row, { attachments: ["attachments/r.pdf", "attachments/cat.png"] as NotePath[] });
    const pack = { status: "ready", value: { task: { id: row.id, path: row.path, line: row.line, title: row.title }, items: [] } } as const;
    render(
      wrap(
        <AppStateProvider value={appStateOf(VAULT)}>
          <TaskAttached detail={detail} pack={pack} apply={() => Promise.resolve(null)} onOpenPdf={onOpenPdf} beforeOpen={null} />
        </AppStateProvider>,
      ),
    );
    await userEvent.click(screen.getByRole("button", { name: "Open r.pdf" }));
    expect(onOpenPdf).toHaveBeenCalledWith("attachments/r.pdf");
    await userEvent.click(screen.getByRole("button", { name: "Open cat.png" }));
    expect(opened).toEqual(["attachments/cat.png"]);
  });
});

describe("R-3.6.36: remote images, loaded only when asked", () => {
  const remote = (target: string) => ({ kind: "external", syntax: "markdown", target }) as const;
  const loadButton = () => screen.getByRole("button", { name: "Load image from example.com" });

  it("on desktop, loads the image through the shell on the click, shows it from a blob: URL and keeps it while the note is open", async () => {
    const { platform, wrap } = setup("desktop");
    const asked: string[] = [];
    platform.loadRemoteImage = (url) => {
      asked.push(url);
      return Promise.resolve(new Blob([PNG], { type: "image/png" }));
    };
    const loads: RemoteLoads = new Map();
    const view = render(wrap(<AttachmentEmbed vault={vault} from={note} link={remote("https://example.com/r.png")} alt="Route" onOpenPdf={() => undefined} remote={loads} />));
    expect(screen.getByRole("link", { name: "Image from example.com (not loaded)" })).toHaveAttribute("href", "https://example.com/r.png");
    expect(screen.queryByRole("img")).toBeNull();
    expect(asked).toEqual([]);
    await userEvent.click(loadButton());
    const img = await screen.findByRole("img", { name: "Route" });
    expect(img.getAttribute("src")).toMatch(/^blob:/);
    expect(img).toHaveAttribute("referrerpolicy", "no-referrer");
    expect(asked).toEqual(["https://example.com/r.png"]);
    // Drawn again (the cursor passed its line): still loaded, not fetched again.
    const url = img.getAttribute("src") ?? "";
    view.unmount();
    await waitFor(() => {
      expect(blobUrls.revoked.has(url)).toBe(true);
    });
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={remote("https://example.com/r.png")} alt="Route" onOpenPdf={() => undefined} remote={loads} />));
    expect((await screen.findByRole("img", { name: "Route" })).getAttribute("src")).toMatch(/^blob:/);
    expect(asked).toHaveLength(1);
  });

  it("on the web, shows the address itself only after the click", async () => {
    const { wrap } = setup("web");
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={remote("https://example.com/r.png")} alt="Route" onOpenPdf={() => undefined} />));
    expect(screen.queryByRole("img")).toBeNull();
    await userEvent.click(loadButton());
    expect(await screen.findByRole("img", { name: "Route" })).toHaveAttribute("src", "https://example.com/r.png");
  });

  it("says when the image couldn't be loaded, and offers the button again", async () => {
    const { platform, wrap } = setup("desktop");
    platform.loadRemoteImage = () => Promise.reject(new Error("unavailable"));
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={remote("https://example.com/r.png")} alt="Route" onOpenPdf={() => undefined} />));
    await userEvent.click(loadButton());
    expect(await screen.findByRole("link", { name: "Couldn’t load the image from example.com" })).toBeInTheDocument();
    expect(loadButton()).toBeEnabled();
    expect(screen.queryByRole("img")).toBeNull();
  });

  it("on the web, loads the image again when the button is clicked after a failure", async () => {
    const { wrap } = setup("web");
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={remote("https://example.com/r.png")} alt="Route" onOpenPdf={() => undefined} />));
    await userEvent.click(loadButton());
    fireEvent.error(await screen.findByRole("img", { name: "Route" }));
    expect(await screen.findByRole("link", { name: "Couldn’t load the image from example.com" })).toBeInTheDocument();
    expect(screen.queryByRole("img")).toBeNull();
    await userEvent.click(loadButton());
    expect(await screen.findByRole("img", { name: "Route" })).toHaveAttribute("src", "https://example.com/r.png");
  });

  it("offers no button for an http or other address", () => {
    const { wrap } = setup("web");
    render(wrap(<AttachmentEmbed vault={vault} from={note} link={remote("http://example.com/r.png")} alt="r" onOpenPdf={() => undefined} />));
    expect(screen.getByRole("link", { name: "Image from example.com (not loaded)" })).toBeInTheDocument();
    expect(screen.queryByRole("button")).toBeNull();
  });
});

describe("R-3.2.48, R-3.6.63: a PDF opened at a page", () => {
  it("reads the shapes of the pages before it, then scrolls to the page", async () => {
    pdf.pages = 5;
    pdf.blank = true;
    const { wrap } = setup("desktop", { "attachments/r.pdf": new Uint8Array([1]) });
    const scrolled: string[] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      scrolled.push(this.getAttribute("data-page") ?? "");
    });
    render(wrap(<PdfPages vault={vault} path={"attachments/r.pdf" as NotePath} page={3} />));
    await waitFor(() => {
      expect(scrolled).toEqual(["3"]);
    });
    expect(pdf.shapes).toEqual([1, 2]);
    // The shapes read are the pages' shapes before they are drawn: the landscape page 1, the portrait page 2.
    const canvas = (n: number) => present(document.querySelector<HTMLCanvasElement>(`canvas[data-page="${String(n)}"]`));
    expect(canvas(1).style.aspectRatio).toBe("2 / 1");
    expect(canvas(2).style.aspectRatio).toBe("0.5 / 1");
  });

  it("says it is loading while the shapes of the pages before it are read", async () => {
    pdf.pages = 5;
    let release: () => void = () => undefined;
    pdf.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    const { wrap } = setup("desktop", { "attachments/r.pdf": new Uint8Array([1]) });
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(() => undefined);
    const view = render(wrap(<PdfPages vault={vault} path={"attachments/r.pdf" as NotePath} page={3} />));
    await waitFor(() => {
      expect(pdf.shapes).toEqual([1, 2]);
    });
    expect(screen.getByText(en["list.loading"])).toBeInTheDocument();
    expect(view.container.querySelectorAll("canvas")).toHaveLength(0);
    release();
    await waitFor(() => {
      expect(view.container.querySelectorAll("canvas")).toHaveLength(5);
    });
    expect(screen.queryByText(en["list.loading"])).toBeNull();
  });

  it("opens at the top without a page, reading no shapes", async () => {
    const { wrap } = setup("desktop", { "attachments/r.pdf": new Uint8Array([1]) });
    const scroll = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(() => undefined);
    const view = render(wrap(<PdfPages vault={vault} path={"attachments/r.pdf" as NotePath} />));
    await waitFor(() => {
      expect(view.container.querySelectorAll("canvas")).toHaveLength(3);
    });
    expect(pdf.shapes).toEqual([]);
    expect(scroll).not.toHaveBeenCalled();
  });
});
