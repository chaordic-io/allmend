// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.168: the release's `latest.json` (app/scripts/updateManifest.ts) names every platform
// that updates in place, each with its download's address at the tag and a signature bound to the
// version; a release missing any of it fails instead of shipping updates the app would refuse.
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { manifest, signedVersion, UPDATE_FILES } from "./updateManifest.ts";

const root = resolve(import.meta.dirname, "..", "..");
const fixtures = join(root, "app/src-tauri/tests/fixtures/update");
// Real signatures made by `tauri signer sign` with the test key (app/src-tauri/tests/update.rs).
const BOUND = readFileSync(join(fixtures, "payload-0.2.0.sig"), "utf8").trim();
const UNBOUND = readFileSync(join(fixtures, "payload-unversioned.sig"), "utf8").trim();

const FILES = ["Allmend_0.2.0_amd64.AppImage", "Allmend.app.tar.gz", "Allmend_0.2.0_x64_en-US.msi", "Allmend_0.2.0_amd64.deb", "Allmend_0.2.0_aarch64.dmg", "SHA256SUMS"];
const withSigs = (files: readonly string[]) => [...files, ...files.filter((f) => UPDATE_FILES.some((u) => f.endsWith(u.suffix))).map((f) => `${f}.sig`)];
const DATE = new Date("2026-12-12T10:00:00Z");

describe("R-3.6.168: latest.json", () => {
  it("names each platform's update at the tag, with its signature", () => {
    const written = manifest(withSigs(FILES), () => BOUND, "v0.2.0", "chaordic-io/allmend", "Notes", DATE);
    expect(written.version).toBe("0.2.0");
    expect(written.notes).toBe("Notes");
    expect(written.pub_date).toBe("2026-12-12T10:00:00.000Z");
    expect(Object.keys(written.platforms).sort()).toEqual(["darwin-aarch64", "darwin-aarch64-app", "linux-x86_64", "linux-x86_64-appimage", "windows-x86_64", "windows-x86_64-msi"]);
    expect(written.platforms["linux-x86_64"]).toEqual({
      url: "https://github.com/chaordic-io/allmend/releases/download/v0.2.0/Allmend_0.2.0_amd64.AppImage",
      signature: BOUND,
    });
    expect(written.platforms["darwin-aarch64-app"]?.url).toBe("https://github.com/chaordic-io/allmend/releases/download/v0.2.0/Allmend.app.tar.gz");
    expect(written.platforms["windows-x86_64-msi"]?.url).toBe("https://github.com/chaordic-io/allmend/releases/download/v0.2.0/Allmend_0.2.0_x64_en-US.msi");
  });

  it("names the platforms the shell's updater looks for (update.rs, tests/update.rs)", () => {
    const shell = readFileSync(join(root, "app/src-tauri/src/update.rs"), "utf8");
    // The deb and rpm read the AppImage's plain entry (`plain_target`).
    expect(shell).toContain('format!("{os}-{}", std::env::consts::ARCH)');
    expect(UPDATE_FILES.flatMap((u) => u.platforms)).toContain("linux-x86_64");
  });

  it.each([
    ["a platform without its update", FILES.filter((f) => !f.endsWith(".msi")), /one \.msi update, found none/],
    ["an update twice", [...FILES, "Other.AppImage"], /one \.AppImage update, found/],
  ])("refuses %s", (_, files, message) => {
    expect(() => manifest(withSigs(files), () => BOUND, "v0.2.0", "o/r", "", DATE)).toThrow(message);
  });

  it("refuses an update without its .sig", () => {
    expect(() => manifest(FILES, () => BOUND, "v0.2.0", "o/r", "", DATE)).toThrow(/has no .*\.sig/);
  });

  it("refuses a signature not bound to the release's version", () => {
    expect(() => manifest(withSigs(FILES), () => UNBOUND, "v0.2.0", "o/r", "", DATE)).toThrow(/signed for no version, not 0\.2\.0/);
    expect(() => manifest(withSigs(FILES), () => BOUND, "v0.3.0", "o/r", "", DATE)).toThrow(/signed for 0\.2\.0, not 0\.3\.0/);
  });

  it("refuses a tag that isn't a version", () => {
    expect(() => manifest(withSigs(FILES), () => BOUND, "0.2.0", "o/r", "", DATE)).toThrow(/not a version tag/);
  });

  it("reads the version a signature is bound to", () => {
    expect(signedVersion(BOUND)).toBe("0.2.0");
    expect(signedVersion(UNBOUND)).toBeNull();
    fc.assert(
      fc.property(fc.string(), (junk) => {
        // Anything that isn't a signature has no version, and reading it never throws.
        const version = signedVersion(junk);
        expect(version === null || typeof version === "string").toBe(true);
      }),
    );
  });

  it("encodes a download's name in its address", () => {
    const files = withSigs(["Allmend 0.2.0.AppImage", "Allmend.app.tar.gz", "Allmend.msi"]);
    const written = manifest(files, () => BOUND, "v0.2.0", "o/r", "", DATE);
    expect(written.platforms["linux-x86_64"]?.url).toBe("https://github.com/o/r/releases/download/v0.2.0/Allmend%200.2.0.AppImage");
  });
});

describe("R-3.6.168: release.yml and tauri.conf.json make the updates the app takes", () => {
  const release = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  const config = JSON.parse(readFileSync(join(root, "app/src-tauri/tauri.conf.json"), "utf8")) as {
    plugins: { updater: { pubkey: string; endpoints: string[]; requireSignedVersion: boolean } };
    bundle: { createUpdaterArtifacts?: unknown };
  };

  it("asks the latest published release, with the version bound to the signature", () => {
    expect(config.plugins.updater.endpoints).toEqual(["https://github.com/chaordic-io/allmend/releases/latest/download/latest.json"]);
    expect(config.plugins.updater.requireSignedVersion).toBe(true);
    // A minisign public key (base64 of its two lines), never a secret key.
    const key = Buffer.from(config.plugins.updater.pubkey, "base64").toString("utf8");
    expect(key).toMatch(/^untrusted comment: minisign public key: [0-9A-F]{16}\n\S+\n?$/);
    // Local and CI builds have no key: only release.yml makes update files.
    expect(config.bundle.createUpdaterArtifacts).toBeUndefined();
  });

  // Decision 2026-12-11-the-update-key-is-given-to-one-signing-job-in-a-tag-only-env (E6): the
  // build no longer makes signed update files with the key (which the earlier expectation pinned,
  // in two steps); one signing job, in the tag-only `release` environment, is the only place
  // the key appears.
  it("builds the update files without the key and signs them in one job, bound to the version", () => {
    const job = (name: string) => {
      const at = release.indexOf(`\n  ${name}:\n`);
      expect(at).toBeGreaterThan(0);
      const next = release.slice(at + 1).search(/\n {2}(# |[a-z-]+:\n)/);
      return release.slice(at, next < 0 ? undefined : at + 1 + next);
    };
    expect(release).not.toMatch(/"createUpdaterArtifacts":\s*true/);
    const sign = job("sign");
    expect(release.match(/TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)?: \$\{\{ secrets\.TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)? \}\}/g)).toHaveLength(2);
    expect(sign.match(/TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)?: \$\{\{ secrets\.TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)? \}\}/g)).toHaveLength(2);
    expect(sign).toContain("if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')");
    expect(sign).toContain("environment: release");
    // Decision 2026-12-22-a-release-tag-is-built-only-from-a-commit-on-main (E6): the signing
    // also waits for the check that the tagged commit is on main (it pinned `needs: [desktop]` before).
    expect(sign).toContain("needs: [desktop, on-main]");
    const onMain = job("on-main");
    expect(onMain).toContain("if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')");
    expect(onMain).toContain("fetch-depth: 0");
    expect(onMain).toContain('git merge-base --is-ancestor "$GITHUB_SHA" origin/main');
    expect(sign).not.toMatch(/tauri build|make |cargo /);
    expect(sign).toContain("install_args: node");
    expect(sign).toContain('npx tauri signer sign --app-version "$version" "../$found"');
    // Each update found wherever its artifact put it (one folder's artifact keeps none), one of each.
    expect(sign).toContain("for pattern in '*.AppImage' '*.app.tar.gz' '*.msi'; do");
    expect(sign).toContain("path: dist/**/*.sig");
    // The Mac app's update file is made, unsigned, where the app was built; all three are kept.
    expect(job("desktop")).toContain('tar -czf "$app.tar.gz" "$app"');
    for (const file of ["appimage/*.AppImage", "macos/*.app.tar.gz", "msi/*.msi"]) expect(release).toContain(`\${{ matrix.out }}/${file}\n`);
    // The release gets the signatures beside the downloads.
    expect(job("publish")).toContain('pattern: "{desktop-*,cli-*,update-signatures}"');
  });

  it("attaches latest.json to the drafted release", () => {
    const at = release.indexOf("\n  publish:\n");
    const job = release.slice(at, release.indexOf("\n  # ", at + 1));
    expect(job).toContain('node app/scripts/updateManifest.ts files "$TAG" "$REPO"');
    // Written into files/, which the draft attaches whole.
    expect(job.indexOf("updateManifest.ts")).toBeLessThan(job.indexOf("gh release create"));
  });
});

// Claims match the code: the 0.1.1 release notes name the update controls as the app labels them
// (R-3.6.168), and claim in-place updates for exactly the files the manifest offers.
describe("R-3.6.168: the release notes describe the updates the app has", () => {
  const en = JSON.parse(readFileSync(join(root, "app/src/i18n/locales/en-US.json"), "utf8")) as Record<string, string>;
  const notes = readFileSync(join(root, "docs/release-notes/0.1.1.md"), "utf8");

  it("names the dialog's choices and the setting as the app labels them", () => {
    for (const key of ["update.install", "update.later", "update.skip", "update.auto", "update.checkNow"]) {
      const label = en[key];
      expect(label, key).toBeDefined();
      expect(notes).toContain(`**${String(label)}**`);
    }
    expect(notes).toContain(`Settings → ${String(en["update.heading"])}`);
  });

  it("claims in-place updates for the AppImage, the macOS app and the msi, and the download page for deb and rpm", () => {
    expect(UPDATE_FILES.map((f) => f.suffix).sort()).toEqual([".AppImage", ".app.tar.gz", ".msi"]);
    expect(notes).toContain("The AppImage, the macOS app and the Windows installer update in place");
    expect(notes).toContain("The deb and rpm were\n  installed by your package manager, so Allmend opens the download page instead.");
  });
});
