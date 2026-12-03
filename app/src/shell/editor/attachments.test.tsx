// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import type { NotePath } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { coreParse } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { VAULT } from "../../test/fakeCore";
import { NoteBuilder } from "../../test/noteBuilder";
import { createFakePlatform, present, renderApp } from "../../test/render";
import { blobUrls } from "../../test/setup";
import { requestAttach } from "../attachments/attach";
import { MAX_ATTACHMENT_BYTES } from "../attachments/files";
import type { PdfDocument } from "../attachments/pdf";

vi.mock("../attachments/pdf", () => ({
  openPdf: (): Promise<PdfDocument> =>
    Promise.resolve({
      pages: 2,
      render: () => Promise.resolve(),
      destroy: () => undefined,
    }),
}));

const NOTE = "Moodboard.md" as NotePath;
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);

async function openBoard(core = createDemoCore({ conflicts: false })) {
  const built = new NoteBuilder(NOTE, "Moodboard")
    .heading(1, "Moodboard")
    .paragraph("Hero: ", { embed: "attachments/hero.png" })
    .paragraph("Brief: ", { embed: "attachments/brief.pdf" })
    .paragraph("Notes: ", { embed: "Landing page" })
    .paragraph("End.")
    .build();
  core.data.notes[NOTE] = { ...built, hash: "h-board" };
  core.data.files["attachments/hero.png"] = PNG;
  core.data.files["attachments/brief.pdf"] = new Uint8Array([0x25, 0x50]);
  core.data.links[`${VAULT.id}|${NOTE}|attachments/hero.png`] = {
    file: "attachments/hero.png" as NotePath,
  };
  core.data.links[`${VAULT.id}|${NOTE}|attachments/brief.pdf`] = {
    file: "attachments/brief.pdf" as NotePath,
  };
  window.location.hash = `#/notes/${encodeURIComponent(NOTE)}`;
  const view = renderApp({ core });
  const root = await waitFor(
    () => {
      const shadow =
        document.querySelector<HTMLElement>(".note__editor")?.shadowRoot;
      const editorRoot = shadow?.querySelector(".cm-editor");
      if (
        shadow === undefined ||
        shadow === null ||
        editorRoot === null ||
        editorRoot === undefined
      )
        throw new Error("editor not ready");
      return shadow;
    },
    { timeout: 3000 },
  );
  const editor = present(
    EditorView.findFromDOM(
      present(root.querySelector<HTMLElement>(".cm-editor")),
    ),
  );
  // jsdom has no layout: a drop lands at the start of the note.
  vi.spyOn(editor, "posAtCoords").mockReturnValue(0);
  return { ...view, core, root, editor };
}

/** The open note's editor root (its shadow root), once the editor is there. */
function editorRoot(): Promise<ShadowRoot> {
  return waitFor(() => {
    const shadow = present(document.querySelector<HTMLElement>(".note__editor")?.shadowRoot);
    present(shadow.querySelector(".cm-editor"));
    return shadow;
  });
}

/**
 * Holds the core's adding of the files, picks them with "Attach file…" and closes the note (after
 * `closing`, say deleting it) before they are added; returns what lets the core go on.
 */
async function closeWhileAdding(
  core: Awaited<ReturnType<typeof openBoard>>["core"],
  files: File[],
  closing = () => undefined,
): Promise<() => void> {
  const add = core.addAttachment.bind(core);
  let release: () => void = () => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  core.addAttachment = async (...args) => {
    await held;
    return add(...args);
  };
  await userEvent.upload(
    screen.getByTestId<HTMLInputElement>("attach-input"),
    files,
  );
  act(() => {
    closing();
    window.location.hash = "#/today";
  });
  await waitFor(() => {
    expect(document.querySelector(".note__editor")).toBeNull();
  });
  return release;
}

/** A paste or drop event carrying files (jsdom has no DataTransfer). */
function withFiles(type: "paste" | "drop", files: File[], text = ""): Event {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const types = text === "" ? ["Files"] : ["text/plain", "Files"];
  const getData = (format: string) => (format === "text/plain" ? text : "");
  Object.defineProperty(
    event,
    type === "paste" ? "clipboardData" : "dataTransfer",
    { value: { files, getData, types } },
  );
  return event;
}

describe("R-3.6.36: attachments in the live preview", () => {
  it("shows an embedded image inline and a PDF as its card; a note embed in a sentence is a link chip", async () => {
    const { root } = await openBoard();
    const img = await waitFor(() =>
      present(root.querySelector<HTMLImageElement>(".cm-embed img")),
    );
    expect(img.alt).toBe("hero.png");
    expect(img.src).toMatch(/^blob:/);
    await waitFor(() => {
      expect(
        root.querySelector(".cm-embed .attachment-card--pdf")?.textContent,
      ).toContain("2 pages");
    });
    expect(root.querySelectorAll(".cm-embed")).toHaveLength(2);
    // R-3.6.106 (notes-round §Q11, assumed 2026-11-30) replaced R-3.6.36's "a note embed stays
    // a link": one inside a sentence is now its link's chip, as any link to a note is.
    expect(
      [...root.querySelectorAll<HTMLElement>(".cm-link-chip")].find((l) => l.dataset["kind"] === "embed")?.textContent,
    ).toBe("Landing page");
  });

  it("shows an image in every link form, with its alt text, and a remote image as a link to it", async () => {
    // R-3.6.36, R-3.1.23 (`|` is an embed's alt text, assumed 2026-11-27), R-3.1.24, R-3.2.22:
    // the core resolves each form; the editor shows what it resolved to.
    const core = createDemoCore({ conflicts: false });
    const note = "trips/Trip.md" as NotePath;
    const built = new NoteBuilder(note, "Trip")
      .heading(1, "Trip")
      .paragraph({ embed: "attachments/full.png" })
      .paragraph({ embed: "byname.png" })
      .paragraph({ embed: "byname.png", alt: "A map of the route" })
      .paragraph({ image: { alt: "Relative", dest: "../images/relative.png" } })
      .paragraph({ image: { alt: "Encoded", dest: "../attachments/my%20pic.png", target: "../attachments/my pic.png" } })
      .paragraph({ image: { alt: "", dest: "<../attachments/my pic.png>", target: "../attachments/my pic.png" } })
      .paragraph({ embed: "my pic.png" })
      .paragraph({ image: { alt: "Remote", dest: "https://example.com/r.png", external: true } })
      .paragraph({ image: { alt: "Script", dest: "javascript:alert(1)", external: true } })
      .paragraph("End.")
      .build();
    core.data.notes[note] = { ...built, hash: "h-trip" };
    const files: Record<string, string> = {
      "attachments/full.png": "attachments/full.png",
      "byname.png": "attachments/byname.png",
      "../images/relative.png": "images/relative.png",
      "../attachments/my pic.png": "attachments/my pic.png",
      "my pic.png": "attachments/my pic.png",
    };
    for (const [target, file] of Object.entries(files)) {
      core.data.files[file] = PNG;
      core.data.links[`${VAULT.id}|${note}|${target}`] = { file: file as NotePath };
    }
    window.location.hash = `#/notes/${encodeURIComponent(note)}`;
    renderApp({ core });
    const root = await editorRoot();
    await waitFor(() => {
      expect([...root.querySelectorAll<HTMLImageElement>(".cm-embed img")].map((i) => i.alt)).toEqual([
        "full.png",
        "byname.png",
        "A map of the route",
        "Relative",
        "Encoded",
        "my pic.png",
        "my pic.png",
      ]);
    });
    for (const img of root.querySelectorAll<HTMLImageElement>(".cm-embed img")) expect(img.src).toMatch(/^blob:/);
    // A remote image is never loaded on its own: a link to it, and only for an http(s) address;
    // an https one offers "Load image from <host>" (R-3.6.36).
    const remote = [...root.querySelectorAll(".attachment-card--remote")];
    expect(remote.map((r) => r.textContent)).toEqual([
      en["attach.remote"].replace("{host}", "example.com") + en["attach.remoteLoad"].replace("{host}", "example.com"),
      en["attach.remote"].replace("{host}", "javascript:alert(1)"),
    ]);
    expect(remote[0]?.querySelector("a")?.getAttribute("href")).toBe("https://example.com/r.png");
    expect(remote[1]?.querySelector("a")).toBeNull();
    expect(root.querySelector('img[src^="https:"]')).toBeNull();
  });

  it("shows an image written by an agent once its file is in the vault", async () => {
    // R-3.6.36: a link to a file that isn't there yet reads as missing, then shows the image
    // when the vault moves on with the file in it.
    const core = createDemoCore({ conflicts: false });
    const built = new NoteBuilder(NOTE, "Moodboard").heading(1, "Moodboard").paragraph({ embed: "later.png" }).paragraph("End.").build();
    core.data.notes[NOTE] = { ...built, hash: "h-board" };
    window.location.hash = `#/notes/${encodeURIComponent(NOTE)}`;
    renderApp({ core });
    const root = await editorRoot();
    await waitFor(() => {
      expect(root.querySelector(".attachment-card--missing")?.textContent).toBe(en["attach.missing"].replace("{name}", "later.png"));
    });
    core.data.files["attachments/later.png"] = PNG;
    core.data.links[`${VAULT.id}|${NOTE}|later.png`] = { file: "attachments/later.png" as NotePath };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["attachments/later.png" as NotePath] });
    });
    await waitFor(() => {
      expect(root.querySelector<HTMLImageElement>(".cm-embed img")?.alt).toBe("later.png");
    });
  });

  it("shows the raw embed while the cursor is on its line, and revokes the image's URL", async () => {
    const { root, editor } = await openBoard();
    const img = await waitFor(() =>
      present(root.querySelector<HTMLImageElement>(".cm-embed img")),
    );
    const url = img.getAttribute("src") ?? "";
    const line = editor.state.doc.line(2);
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(line.from + 2) });
    });
    expect(root.querySelector(".cm-embed img")).toBeNull();
    expect(root.querySelector(".cm-content")?.textContent).toContain(
      "![[attachments/hero.png]]",
    );
    await waitFor(() => {
      expect(blobUrls.revoked.has(url)).toBe(true);
    });
  });

  it("R-3.6.37: opens the PDF viewer from the card", async () => {
    const { root } = await openBoard();
    const card = await waitFor(() =>
      present(
        root.querySelector<HTMLElement>(".cm-embed .attachment-card--pdf"),
      ),
    );
    fireEvent.click(card);
    expect(
      await screen.findByRole("dialog", { name: "brief.pdf" }),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: en["attach.close"] }),
    );
    expect(screen.queryByRole("dialog", { name: "brief.pdf" })).toBeNull();
  });
});

describe("R-3.6.38: adding files to a note", () => {
  it("adds a pasted screenshot under a dated name and inserts its link at the cursor", async () => {
    const { root, core, editor } = await openBoard();
    const end = editor.state.doc.length;
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(end) });
    });
    const content = present(root.querySelector<HTMLElement>(".cm-content"));
    act(() => {
      content.dispatchEvent(
        withFiles("paste", [
          new File([PNG], "image.png", { type: "image/png" }),
        ]),
      );
    });
    await waitFor(() => {
      expect(editor.state.doc.toString()).toMatch(
        // On a line of its own, the cursor on the blank line after it (R-3.6.38 as amended 2026-11-27).
        /\n!\[\[attachments\/Pasted image [^\]]+\.png\]\]\n$/,
      );
    });
    expect(core.attached).toHaveLength(1);
    expect(core.attached[0]).toMatchObject({
      vault: VAULT.id,
      note: NOTE,
      size: 4,
    });
    expect(core.attached[0]?.fileName).toMatch(
      /^Pasted image \d\d-\d\d-\d{4} \d\d\.\d\d.*\.png$/,
    );
  });

  it("pastes the text, not a picture of it, when the clipboard has text as well as files", async () => {
    // Word, Excel and browsers put text/plain and a rendered image on the clipboard (R-3.6.38).
    const { root, core, editor } = await openBoard();
    act(() => {
      editor.dispatch({
        selection: EditorSelection.cursor(editor.state.doc.length),
      });
    });
    const content = present(root.querySelector<HTMLElement>(".cm-content"));
    const event = withFiles(
      "paste",
      [new File([PNG], "image.png", { type: "image/png" })],
      "A1\tB1",
    );
    act(() => {
      content.dispatchEvent(event);
    });
    await waitFor(() => {
      expect(editor.state.doc.toString().endsWith("A1\tB1")).toBe(true);
    });
    expect(core.attached).toEqual([]);
  });

  it("attaches a file copied in the file manager, whose name comes along as text", async () => {
    // macOS Finder puts the copied file's name on the clipboard as text/plain (R-3.6.38).
    const { root, core, editor } = await openBoard();
    const before = editor.state.doc.toString();
    const content = present(root.querySelector<HTMLElement>(".cm-content"));
    act(() => {
      content.dispatchEvent(
        withFiles(
          "paste",
          [new File(["%PDF"], "report.pdf", { type: "application/pdf" })],
          "report.pdf",
        ),
      );
    });
    await waitFor(() => {
      // A link goes on a line of its own, after the title line the drop landed on (R-3.6.38 as
      // amended 2026-11-27: a link is never joined to a line of text).
      expect(editor.state.doc.toString()).toBe(
        before.replace("# Moodboard\n", "# Moodboard\n![[attachments/report.pdf]]\n\n"),
      );
    });
    expect(core.attached.map((a) => a.fileName)).toEqual(["report.pdf"]);
  });

  it("refuses a file named as a note, saying notes can't be attached", async () => {
    // R-3.10.10: the core refuses it (`invalid`, field `file_name`); nothing is written.
    const { root, core, editor } = await openBoard();
    const before = editor.state.doc.toString();
    act(() => {
      present(root.querySelector<HTMLElement>(".cm-content")).dispatchEvent(
        withFiles("drop", [new File(["# Plan"], "Plan.MD")]),
      );
    });
    expect(
      await screen.findByText("Plan.MD is a note, so it can’t be attached."),
    ).toBeInTheDocument();
    expect(core.data.files["attachments/Plan.MD"]).toBeUndefined();
    expect(editor.state.doc.toString()).toBe(before);
  });

  it("adds a dropped file under its own name where it was dropped", async () => {
    const { root, core, editor } = await openBoard();
    const content = present(root.querySelector<HTMLElement>(".cm-content"));
    act(() => {
      content.dispatchEvent(
        withFiles("drop", [
          new File(["a,b"], "data.csv", { type: "text/csv" }),
        ]),
      );
    });
    await waitFor(() => {
      expect(
        // On a line of its own after the line it was dropped on (R-3.6.38 as amended 2026-11-27).
        editor.state.doc.toString().startsWith("# Moodboard\n![[attachments/data.csv]]\n"),
      ).toBe(true);
    });
    expect(core.attached.map((a) => a.fileName)).toEqual(["data.csv"]);
  });

  it("refuses a file over 32 MiB with a message, before the core is asked", async () => {
    const { root, core } = await openBoard();
    const big = new File(["x"], "movie.mov");
    Object.defineProperty(big, "size", { value: MAX_ATTACHMENT_BYTES + 1 });
    act(() => {
      present(root.querySelector<HTMLElement>(".cm-content")).dispatchEvent(
        withFiles("drop", [big]),
      );
    });
    expect(
      await screen.findByText(
        "movie.mov is too large to attach. Files can be up to 32 MB.",
      ),
    ).toBeInTheDocument();
    expect(core.attached).toEqual([]);
  });

  it("says why the core refused a file", async () => {
    const { root, core } = await openBoard();
    core.failNext(
      "addAttachment",
      Object.assign(new Error("x"), { code: "io" }) as never,
    );
    act(() => {
      present(root.querySelector<HTMLElement>(".cm-content")).dispatchEvent(
        withFiles("drop", [new File(["a"], "a.txt")]),
      );
    });
    expect(
      await screen.findByText(`Couldn’t attach a.txt. ${en["error.io"]}`),
    ).toBeInTheDocument();
  });

  // Regression (the product owner's PNG picked with "Attach file…" in the desktop app, 2026-11-27):
  // picked right after opening the note, its link went in at the start of the title line with the
  // cursor on it, so the raw link showed and the image never did.
  it("shows a PNG picked with Attach file… right after the note opened, on a line of its own", async () => {
    const { core, root, editor } = await openBoard();
    core.data.links[`${VAULT.id}|${NOTE}|attachments/route map.png`] = { file: "attachments/route map.png" as NotePath };
    await userEvent.click(screen.getByRole("button", { name: en["attach.button"] }));
    await userEvent.upload(screen.getByTestId<HTMLInputElement>("attach-input"), new File([PNG], "route map.png", { type: "image/png" }));
    await waitFor(() => {
      expect(editor.state.doc.toString().startsWith("# Moodboard\n![[attachments/route map.png]]\n")).toBe(true);
    });
    const img = await waitFor(() => present(root.querySelector<HTMLImageElement>('.cm-embed img[alt="route map.png"]')));
    expect(img.src).toMatch(/^blob:/);
    expect(editor.state.doc.lineAt(editor.state.selection.main.head).text).toBe("");
  });

  it("adds picked files with Attach file…, and from the command palette", async () => {
    const { core, editor } = await openBoard();
    const input = screen.getByTestId<HTMLInputElement>("attach-input");
    const picked = vi.fn();
    input.addEventListener("click", picked);
    await userEvent.click(
      screen.getByRole("button", { name: en["attach.button"] }),
    );
    expect(picked).toHaveBeenCalledTimes(1);
    await userEvent.upload(
      input,
      new File(["%PDF"], "brief 2.pdf", { type: "application/pdf" }),
    );
    await waitFor(() => {
      expect(editor.state.doc.toString()).toContain(
        "![[attachments/brief 2.pdf]]",
      );
    });
    expect(core.attached.map((a) => a.fileName)).toEqual(["brief 2.pdf"]);
    // Uploading clicks the input too.
    const before = picked.mock.calls.length;
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(
      screen.getByRole("combobox", { name: en["palette.title"] }),
      en["attach.button"],
    );
    // Enter waits for the notes and tasks the text finds (none), then runs the command.
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(picked).toHaveBeenCalledTimes(before + 1);
    });
  });
});

describe("R-3.6.38: files attached while the note isn't open", () => {
  it("offers Attach file… only once the note has loaded", async () => {
    const core = createDemoCore({ conflicts: false });
    const read = core.readNote.bind(core);
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    core.readNote = async (vault, path) => {
      if (path === NOTE) await held;
      return read(vault, path);
    };
    const opening = openBoard(core);
    const button = await screen.findByRole("button", {
      name: en["attach.button"],
    });
    expect(button).toBeDisabled();
    // The command palette's request finds no note to attach to yet either.
    const input = screen.getByTestId<HTMLInputElement>("attach-input");
    const picked = vi.fn();
    input.addEventListener("click", picked);
    act(() => {
      requestAttach();
    });
    expect(picked).not.toHaveBeenCalled();
    release();
    await opening;
    expect(
      screen.getByRole("button", { name: en["attach.button"] }),
    ).toBeEnabled();
  });

  it("appends the links to the end of the note when it was closed before they went in, and says so", async () => {
    // R-3.6.38 (docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md): no
    // file is left unlinked; the core appends the links (append_to_note) once the editor is gone.
    const { core } = await openBoard();
    // Another note is opened before the core has added the files.
    const release = await closeWhileAdding(core, [
      new File(["a,b"], "data.csv"),
      new File(["c"], "more.csv"),
    ]);
    release();
    expect(
      await screen.findByText(
        "“Moodboard” was closed before the links to data.csv and more.csv could go in, so they’re at the end of the note now.",
      ),
    ).toBeInTheDocument();
    expect(core.attached.map((a) => a.fileName)).toEqual([
      "data.csv",
      "more.csv",
    ]);
    expect(core.applied.at(-1)?.ops).toEqual([
      {
        kind: "append_to_note",
        path: NOTE,
        text: "![[attachments/data.csv]]\n![[attachments/more.csv]]",
        heading: null,
      },
    ]);
    expect(
      core.data.notes[NOTE]?.text.endsWith(
        "End.\n![[attachments/data.csv]]\n![[attachments/more.csv]]\n",
      ),
    ).toBe(true);
  });

  it("leaves a note deleted while its files were added deleted, and says they are unlinked", async () => {
    // append_to_note creates a missing note (R-3.1.57): the links must not bring it back (R-3.6.38).
    const { core } = await openBoard();
    // The note is deleted, which closes its editor, before the core has added the file.
    const release = await closeWhileAdding(
      core,
      [new File(["a,b"], "data.csv")],
      () => {
        Reflect.deleteProperty(core.data.notes, NOTE);
      },
    );
    release();
    expect(
      await screen.findByText(
        "data.csv is in the vault now, but “Moodboard” was closed before its link could go in.",
      ),
    ).toBeInTheDocument();
    expect(core.data.notes[NOTE]).toBeUndefined();
    expect(
      core.applied
        .flatMap((a) => a.ops)
        .some((op) => op.kind === "append_to_note"),
    ).toBe(false);
  });

  it("says the files are unlinked when even appending their links fails", async () => {
    const { core } = await openBoard();
    const release = await closeWhileAdding(core, [
      new File(["a,b"], "data.csv"),
    ]);
    core.failNext(
      "applyOps",
      Object.assign(new Error("x"), { code: "io" }) as never,
    );
    release();
    expect(
      await screen.findByText(
        "data.csv is in the vault now, but “Moodboard” was closed before its link could go in.",
      ),
    ).toBeInTheDocument();
  });
});

describe("R-3.6.36: Ctrl/Cmd-click on a plain link to a file", () => {
  async function openLinks() {
    const core = createDemoCore({ conflicts: false });
    const built = new NoteBuilder("Files.md", "Files")
      .heading(1, "Files")
      .paragraph("See ", { link: "attachments/r.pdf" }, " and ", {
        link: "attachments/d.csv",
      })
      .build();
    core.data.notes["Files.md"] = { ...built, hash: "h-files" };
    core.data.files["attachments/r.pdf"] = new Uint8Array([0x25, 0x50]);
    core.data.files["attachments/d.csv"] = new Uint8Array([0x61]);
    core.data.links[`${VAULT.id}|Files.md|attachments/r.pdf`] = {
      file: "attachments/r.pdf" as NotePath,
    };
    core.data.links[`${VAULT.id}|Files.md|attachments/d.csv`] = {
      file: "attachments/d.csv" as NotePath,
    };
    window.location.hash = "#/notes/Files.md";
    const opened: string[] = [];
    const platform = createFakePlatform("desktop");
    platform.openFile = (_vault, path) => {
      opened.push(path);
      return Promise.resolve();
    };
    renderApp({ core, platform });
    const root = await waitFor(
      () => {
        const shadow =
          document.querySelector<HTMLElement>(".note__editor")?.shadowRoot;
        if (
          shadow?.querySelector(".cm-link") === null ||
          shadow === undefined ||
          shadow === null
        )
          throw new Error("editor not ready");
        return shadow;
      },
      { timeout: 3000 },
    );
    // A link off the cursor is a chip (R-3.6.96); it keeps `cm-link` and its target, so it is
    // found by the target the raw `[[target]]` names.
    const link = (text: string) =>
      present(
        [...root.querySelectorAll<HTMLElement>(".cm-link")].find(
          (l) => l.textContent === text || `[[${l.dataset["target"] ?? ""}]]` === text,
        ),
      );
    return { core, opened, link };
  }

  it("opens a PDF in the viewer, and any other file as its card would", async () => {
    const { opened, link } = await openLinks();
    fireEvent.click(link("[[attachments/r.pdf]]"), { ctrlKey: true });
    expect(
      await screen.findByRole("dialog", { name: "r.pdf" }),
    ).toBeInTheDocument();
    expect(opened).toEqual([]);
    await userEvent.click(
      screen.getByRole("button", { name: en["attach.close"] }),
    );
    fireEvent.click(link("[[attachments/d.csv]]"), { metaKey: true });
    await waitFor(() => {
      expect(opened).toEqual(["attachments/d.csv"]);
    });
    expect(window.location.hash).toBe("#/notes/Files.md");
  });
});

describe("R-3.6.65: embeds and links in a drawn table cell", () => {
  // An embed's own controls keep their click (R-3.6.36), and Ctrl/Cmd-click on a cell's link
  // opens it (R-3.6.19), as they do elsewhere in the live view; a plain click edits the cell, its
  // caret where clicked (docs/decisions/2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts.md).
  const TABLE_NOTE = "Table.md" as NotePath;
  async function openTable() {
    const core = createDemoCore({ conflicts: false });
    const text = "# Table\n\n| Brief | Remote | Link |\n|--|--|--|\n| ![[attachments/brief.pdf]] | ![Remote](https://example.com/a.png) | [[attachments/r.pdf]] |\n\nEnd.\n";
    core.data.notes[TABLE_NOTE] = { text, parsed: coreParse(TABLE_NOTE, text), hash: "h-table" };
    for (const file of ["attachments/brief.pdf", "attachments/r.pdf"]) {
      core.data.files[file] = new Uint8Array([0x25, 0x50]);
      core.data.links[`${VAULT.id}|${TABLE_NOTE}|${file}`] = { file: file as NotePath };
    }
    const loaded: string[] = [];
    const platform = createFakePlatform("desktop");
    platform.loadRemoteImage = (url) => {
      loaded.push(url);
      return new Promise<Blob>(() => undefined);
    };
    window.location.hash = `#/notes/${encodeURIComponent(TABLE_NOTE)}`;
    renderApp({ core, platform });
    const root = await editorRoot();
    const editor = present(EditorView.findFromDOM(present(root.querySelector<HTMLElement>(".cm-editor"))));
    await waitFor(() => {
      present(root.querySelector(".cm-table .cm-embed .attachment-card--pdf"));
    });
    return { root, editor, loaded, text };
  }

  /** A mousedown as the browser sends it, then the click once its mouseup comes. */
  async function press(el: Element, init: MouseEventInit = {}) {
    const kept = fireEvent.mouseDown(el, init);
    await act(async () => {
      await Promise.resolve();
    });
    fireEvent.click(el, init);
    return kept;
  }

  it("opens a PDF from its card and loads a remote image from its button, the grid staying drawn", async () => {
    const { root, editor, loaded } = await openTable();
    const before = editor.state.selection.main.head;
    const card = present(root.querySelector(".cm-table .cm-embed .attachment-card--pdf"));
    expect(await press(card)).toBe(true);
    expect(card.isConnected).toBe(true);
    expect(await screen.findByRole("dialog", { name: "brief.pdf" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["attach.close"] }));
    const load = present(root.querySelector(".cm-table .cm-embed .attachment-card__load"));
    expect(await press(load)).toBe(true);
    expect(loaded).toEqual(["https://example.com/a.png"]);
    expect(root.querySelector(".cm-table")).not.toBeNull();
    expect(editor.state.selection.main.head).toBe(before);
  });

  it("opens a cell's link on Ctrl/Cmd-click, and a plain click edits the cell", async () => {
    const { root, editor, text } = await openTable();
    const before = editor.state.selection.main.head;
    // The cell's link is a chip (R-3.6.96), found by its target.
    const link = () => present([...root.querySelectorAll<HTMLElement>(".cm-table .cm-link")].find((l) => l.dataset["target"] === "attachments/r.pdf"));
    expect(fireEvent.mouseDown(link(), { ctrlKey: true })).toBe(false);
    expect(await screen.findByRole("dialog", { name: "r.pdf" })).toBeInTheDocument();
    expect(editor.state.selection.main.head).toBe(before);
    expect(root.querySelector(".cm-table")).not.toBeNull();
    await userEvent.click(screen.getByRole("button", { name: en["attach.close"] }));
    fireEvent.mouseDown(link(), { metaKey: true });
    expect(await screen.findByRole("dialog", { name: "r.pdf" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["attach.close"] }));
    // A plain click edits the cell in place, its caret where clicked (here, where the browser can't
    // tell, at the end of the cell's text); the grid stays drawn (R-3.6.65 as changed by docs/proposals/visual-tables.md §3.2: the grid went
    // and the cursor went to the cell's text).
    await act(async () => {
      fireEvent.mouseDown(link());
      await Promise.resolve();
    });
    const cell = "[[attachments/r.pdf]]";
    await waitFor(() => {
      expect(root.querySelector(".cm-table .cm-table__cell-editor")).not.toBeNull();
    });
    expect(editor.state.selection.main.head).toBe(text.indexOf(cell) + cell.length);
    expect(root.querySelector(".cm-table")).not.toBeNull();
  });
});
