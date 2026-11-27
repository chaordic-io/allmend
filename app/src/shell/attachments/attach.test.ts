import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
import { createFakeCore } from "../../test/fakeCore";
import { addFiles, onAttachRequest, prepareFiles, requestAttach } from "./attach";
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

  it("hands the command palette's request to whoever listens, until they stop", () => {
    const listener = vi.fn();
    const stop = onAttachRequest(listener);
    requestAttach();
    stop();
    requestAttach();
    expect(listener).toHaveBeenCalledTimes(1);
  });
});
