// SPDX-License-Identifier: AGPL-3.0-or-later
import { Text } from "@codemirror/state";
import fc from "fast-check";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
import { createFakeCore } from "../../test/fakeCore";
import { addEach, addFiles, linkInsertion, onAttachRequest, prepareFiles, refusalOf, refusalText, requestAttach } from "./attach";
import { MAX_ATTACHMENT_BYTES } from "./files";

const vault = "v-personal" as VaultId;
const note = "Inbox.md" as NotePath;

/** A file of `size` bytes without allocating them (only `size` and the name are read here). */
function sized(name: string, size: number, type = "application/octet-stream"): File {
  const file = new File(["x"], name, { type });
  Object.defineProperty(file, "size", { value: size });
  return file;
}

describe("R-3.6.38: adding files", () => {
  it("refuses a file over 32 MiB before the core is asked, and takes one at the limit", () => {
    const { accepted, tooLarge } = prepareFiles([sized("big.mov", MAX_ATTACHMENT_BYTES + 1), sized("ok.mov", MAX_ATTACHMENT_BYTES)], false, () => "unused");
    expect(tooLarge.map((f) => f.name)).toEqual(["big.mov"]);
    expect(accepted.map((f) => f.name)).toEqual(["ok.mov"]);
  });

  it("names a pasted screenshot, and keeps a dropped or picked file's own name", () => {
    const shot = new File(["p"], "image.png", { type: "image/png" });
    expect(prepareFiles([shot], true, () => "Pasted image 27-11-2026 14.03").accepted.map((f) => f.name)).toEqual(["Pasted image 27-11-2026 14.03.png"]);
    expect(prepareFiles([shot], false, () => "unused").accepted.map((f) => f.name)).toEqual(["image.png"]);
  });

  it("adds each file through the core and collects the links, and what failed", async () => {
    const core = createFakeCore();
    core.failNext("addAttachment", new CoreError("io", "disk full"));
    const files = [
      { file: new File(["a"], "a.txt"), name: "a.txt" },
      { file: new File(["b"], "b.txt"), name: "b.txt" },
    ];
    const { links, added, failed } = await addFiles(core, vault, note, files);
    expect(links).toEqual(["![[attachments/b.txt]]"]);
    expect(added).toEqual(["b.txt"]);
    expect(failed.map((f) => [f.name, f.error.code])).toEqual([["a.txt", "io"]]);
    // The failed call rejected before the fake recorded it.
    expect(core.attached.map((a) => [a.fileName, a.size])).toEqual([["b.txt", 1]]);
    expect([...(core.data.files["attachments/b.txt"] ?? [])]).toEqual([98]);
  });

  it("adds each file through the call given, a folder's addFile too, reporting the names the core gave (R-3.6.64)", async () => {
    const core = createFakeCore();
    const files = [{ file: new File(["a"], "a: b.txt"), name: "a: b.txt" }];
    const { links, added, failed } = await addEach(files, (name, bytes) => core.addFile(vault, "Work", name.replace(":", "-"), bytes));
    expect(links).toEqual(["![[Work/a- b.txt]]"]);
    expect(added).toEqual(["a- b.txt"]);
    expect(failed).toEqual([]);
  });

  it("tells a note's name from a hidden one, both refused with field file_name (R-3.10.26)", () => {
    const invalid = (field?: string) => new CoreError("invalid", "refused", field);
    expect(refusalOf(invalid("bytes"), "big.bin")).toBe("tooLarge");
    expect(refusalOf(invalid("file_name"), "Plan.md")).toBe("isNote");
    expect(refusalOf(invalid("file_name"), ".notes.MD")).toBe("isNote");
    expect(refusalOf(invalid("file_name"), ".env")).toBe("failed");
    expect(refusalOf(invalid("file_name"), " .gitignore")).toBe("failed");
    expect(refusalOf(invalid(), "a.txt")).toBe("failed");
    expect(refusalOf(new CoreError("conflict", "taken"), "a.txt")).toBe("failed");
    // Whatever the name, a refusal with field `bytes` is too large and one without a field never a note.
    fc.assert(
      fc.property(fc.string(), (name) => refusalOf(invalid("bytes"), name) === "tooLarge" && refusalOf(invalid(), name) === "failed"),
    );
  });

  it("says each refusal with its own message and values (R-3.6.38)", () => {
    const invalid = (field?: string) => new CoreError("invalid", "refused", field);
    const said: { key: string; values: Record<string, string> }[] = [];
    const t = (key: string, values: Record<string, string>) => {
      said.push({ key, values });
      return key;
    };
    expect(refusalText(t, "big.bin", invalid("bytes"), "25 MB", "Too large")).toBe("attach.tooLarge");
    expect(refusalText(t, "Plan.md", invalid("file_name"), "25 MB", "Invalid")).toBe("attach.isNote");
    expect(refusalText(t, "a.txt", new CoreError("io", "disk"), "25 MB", "The disk failed")).toBe("attach.failed");
    expect(said).toEqual([
      { key: "attach.tooLarge", values: { name: "big.bin", limit: "25 MB" } },
      { key: "attach.isNote", values: { name: "Plan.md" } },
      { key: "attach.failed", values: { name: "a.txt", reason: "The disk failed" } },
    ]);
    // Whatever the name and error, the message is the one for refusalOf's answer.
    const errors = fc.oneof(
      fc.constantFrom("bytes", "file_name", undefined).map((field) => invalid(field)),
      fc.constantFrom("io", "conflict", "notFound").map((code) => new CoreError(code as "io", "x")),
    );
    fc.assert(
      fc.property(fc.string(), errors, (name, error) => refusalText((key) => key, name, error, "1 MB", "why") === `attach.${refusalOf(error, name)}`),
    );
  });

  it("hands the command palette's request to whoever listens, until they stop", () => {
    const listener = vi.fn();
    const stop = onAttachRequest(listener);
    requestAttach();
    stop();
    requestAttach();
    expect(listener).toHaveBeenCalledTimes(1);
  });
});

describe("R-3.6.38: where added files' links go", () => {
  const apply = (text: string, head: number, fmEnd: number | null, links: readonly string[]) => {
    const doc = Text.of(text.split("\n"));
    const place = linkInsertion(doc, head, fmEnd, links);
    const after = text.slice(0, place.from) + place.insert + text.slice(place.from);
    return { after, cursorLine: Text.of(after.split("\n")).lineAt(place.cursor).number, place };
  };

  // Regression: "Attach file…" right after opening a note put the link at offset 0, joined to the
  // title line (`![[x.png]]# Title`), with the cursor on it, so the image never showed.
  it("puts the link after the title when the cursor is still at the start of the note", () => {
    const { after, cursorLine } = apply("# Title\n\nText.\n", 0, null, ["![[attachments/x.png]]"]);
    expect(after).toBe("# Title\n![[attachments/x.png]]\n\nText.\n");
    expect(cursorLine).toBe(3);
  });

  it("fills a blank line, and never splits a line of text", () => {
    expect(apply("a\n\nb", 2, null, ["L"]).after).toBe("a\nL\n\nb");
    expect(apply("abc\nnext", 1, null, ["L", "M"]).after).toBe("abc\nL\nM\n\nnext");
    expect(apply("abc", 3, null, ["L"]).after).toBe("abc\nL\n");
  });

  it("goes after the frontmatter when the cursor is in it", () => {
    const text = "---\ntags: [a]\n---\nBody";
    expect(apply(text, 0, 17, ["L"]).after).toBe("---\ntags: [a]\n---\nL\n\nBody");
  });

  it("keeps every line of the text, puts each link on a line of its own and the cursor on a blank line after them", () => {
    const line = fc.stringMatching(/^[a-z #-]{0,6}$/);
    fc.assert(
      fc.property(fc.array(line, { minLength: 1, maxLength: 6 }), fc.nat(), fc.array(fc.constantFrom("![[a.png]]", "![[b c.pdf]]"), { minLength: 1, maxLength: 3 }), (lines, at, links) => {
        const text = lines.join("\n");
        const head = at % (text.length + 1);
        const { after, cursorLine, place } = apply(text, head, null, links);
        const out = after.split("\n");
        // The text's lines are all there, in order, unchanged; the links are whole lines.
        const firstLink = out.indexOf(links[0] ?? "");
        expect(out.slice(firstLink, firstLink + links.length)).toEqual(links);
        const rest = [...out.slice(0, firstLink), ...out.slice(firstLink + links.length)];
        expect(rest.filter((l) => l !== "")).toEqual(lines.filter((l) => l !== ""));
        expect(out[cursorLine - 1]?.trim()).toBe("");
        expect(cursorLine).toBe(firstLink + links.length + 1);
        expect(place.cursor).toBeLessThanOrEqual(after.length);
      }),
    );
  });
});
