// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import { LOCALES } from "../../i18n/locales";
import { extensionForType, extensionOf, fileNameOf, formatSize, isFileTarget, kindOf, MAX_ATTACHMENT_BYTES, mimeOf, namesOnlyText, needsPastedName, pastedStamp } from "./files";

describe("R-3.6.36: how an attachment is shown", () => {
  it("shows images and PDFs as previews and everything else as a file card", () => {
    expect(kindOf("attachments/a.PNG")).toBe("image");
    expect(kindOf("attachments/scan.jpeg")).toBe("image");
    expect(kindOf("attachments/logo.svg")).toBe("image");
    expect(kindOf("attachments/receipt.pdf")).toBe("pdf");
    expect(kindOf("attachments/data.csv")).toBe("other");
    expect(kindOf("attachments/README")).toBe("other");
  });

  it("gives an SVG the image type, so <img> shows it, and anything unknown no runnable type", () => {
    expect(mimeOf("a/logo.svg")).toBe("image/svg+xml");
    expect(mimeOf("a/r.pdf")).toBe("application/pdf");
    expect(mimeOf("a/page.html")).toBe("application/octet-stream");
  });

  it("names the file and its extension from the path's last segment only", () => {
    expect(fileNameOf("attachments/sub/x y.tar.gz")).toBe("x y.tar.gz");
    expect(extensionOf("attachments/v1.2/notes")).toBe("");
    expect(extensionOf(".hidden")).toBe("");
  });

  it("treats an embed as a file only when it names one with an extension other than .md", () => {
    expect(isFileTarget("attachments/a.png")).toBe(true);
    expect(isFileTarget("Meeting notes")).toBe(false);
    expect(isFileTarget("Meeting notes.md")).toBe(false);
    expect(isFileTarget("Plan#Goals")).toBe(false);
  });

  it("formats sizes in the locale's numbers, in steps of 1024", () => {
    const en = createIntl({ locale: "en-US" });
    const de = createIntl({ locale: "de-DE" });
    expect(formatSize(en, 512)).toBe("512 byte");
    expect(formatSize(en, 1536)).toBe("1.5 kB");
    expect(formatSize(de, 1536)).toBe("1,5 kB");
    expect(formatSize(en, MAX_ATTACHMENT_BYTES)).toBe("32 MB");
  });
});

describe("R-3.6.38: a pasted image's name", () => {
  it("names pasted images that came without a name of their own", () => {
    expect(needsPastedName({ name: "", type: "image/png" })).toBe(true);
    expect(needsPastedName({ name: "image.png", type: "image/png" })).toBe(true);
    expect(needsPastedName({ name: "holiday.png", type: "image/png" })).toBe(false);
    expect(needsPastedName({ name: "image.png", type: "application/octet-stream" })).toBe(false);
    expect(extensionForType("image/jpeg")).toBe("jpg");
    expect(extensionForType("image/x-unknown")).toBe("png");
  });

  it("writes the date and time the locale's way", () => {
    const at = new Date(2026, 10, 27, 14, 3);
    expect(pastedStamp("en-GB", at)).toEqual({ date: "27-11-2026", time: "14.03" });
    expect(pastedStamp("de-DE", at)).toEqual({ date: "27.11.2026", time: "14.03" });
    expect(pastedStamp("en-US", at).date).toBe("11-27-2026");
  });

  it("never holds a character a file name can't, in any locale, at any time", () => {
    fc.assert(
      fc.property(fc.constantFrom(...LOCALES), fc.date({ min: new Date(1970, 0, 1), max: new Date(2200, 0, 1), noInvalidDate: true }), (locale, at) => {
        const { date, time } = pastedStamp(locale, at);
        for (const part of [date, time]) {
          expect(part).not.toMatch(/[\\/:*?"<>|]/);
          expect(part).not.toMatch(/\p{Cc}/u);
          expect(part.trim()).toBe(part);
          expect(part).not.toBe("");
        }
      }),
    );
  });
});

describe("R-3.10.10: the size limit", () => {
  it("is the core's own limit, so the UI refuses exactly what the core refuses and says the right size", () => {
    // The one definition is vault-core's (session/attach.rs); this copy exists so the UI can refuse
    // a file before its bytes are read, and must not drift from it.
    const source = readFileSync(join(import.meta.dirname, "..", "..", "..", "..", "crates", "vault-core", "src", "session", "attach.rs"), "utf8");
    const found = /pub const MAX_ATTACHMENT_BYTES: usize = ([\d_ *]+);/.exec(source);
    const expression = found?.[1] ?? "";
    const core = expression
      .split("*")
      .map((factor) => Number(factor.trim().replaceAll("_", "")))
      .reduce((a, b) => a * b, 1);
    expect(expression).not.toBe("");
    expect(MAX_ATTACHMENT_BYTES).toBe(core);
  });
});

describe("R-3.6.38: a clipboard's text that only names the pasted files", () => {
  it("counts the files' names, paths and file:// URIs as no text, one per line", () => {
    expect(namesOnlyText("", ["report.pdf"])).toBe(true);
    // macOS Finder: the name; Linux file managers: the path or URI; Windows Explorer: the path.
    expect(namesOnlyText("report.pdf", ["report.pdf"])).toBe(true);
    expect(namesOnlyText("/home/a/Q3 report.pdf\n/home/a/b.png\n", ["Q3 report.pdf", "b.png"])).toBe(true);
    expect(namesOnlyText("file:///home/a/Q3%20report.pdf\r\n", ["Q3 report.pdf"])).toBe(true);
    expect(namesOnlyText("C:\\Users\\a\\report.pdf", ["report.pdf"])).toBe(true);
    expect(namesOnlyText("file:///a/%E0%A4%A.pdf", ["%E0%A4%A.pdf"])).toBe(true);
  });

  it("keeps any other text as text", () => {
    expect(namesOnlyText("A1\tB1", ["image.png"])).toBe(false);
    expect(namesOnlyText("report.pdf\nsee above", ["report.pdf"])).toBe(false);
    expect(namesOnlyText("other.pdf", ["report.pdf"])).toBe(false);
  });

  it("is text whenever a line names no pasted file", () => {
    const name = fc.stringMatching(/^[a-z]{1,8}\.(png|pdf)$/);
    fc.assert(
      fc.property(fc.array(name, { minLength: 1, maxLength: 4 }), fc.string(), (names, extra) => {
        const line = extra.trim();
        const listed = names.join("\n");
        expect(namesOnlyText(listed, names)).toBe(true);
        // A line with no separator is a name, never a path or URI.
        if (line !== "" && !/[\r\n/\\]/.test(extra) && !names.includes(line)) expect(namesOnlyText(`${listed}\n${extra}`, names)).toBe(false);
      }),
    );
  });
});
