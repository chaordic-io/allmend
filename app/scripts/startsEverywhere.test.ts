// SPDX-License-Identifier: AGPL-3.0-or-later
// The desktop app starts on every supported machine (R-3.6.137 to R-3.6.140;
// docs/proposals/starts-everywhere.md): what the help page, the release notes and the README claim
// is what the bundle configuration and release.yml do.
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(import.meta.dirname, "..", "..");
const read = (path: string): string => readFileSync(join(root, path), "utf8");

interface TauriConfig {
  version: string;
  app: { windows: { label: string; create?: boolean }[] };
  bundle: { macOS?: { signingIdentity?: string }; windows?: { webviewInstallMode?: { type: string } } };
}

const config = JSON.parse(read("app/src-tauri/tauri.conf.json")) as TauriConfig;
const release = read(".github/workflows/release.yml");
const help = read("docs/help/if-allmend-doesnt-start.md");
// The current version's notes: the page people download from (release.yml requires them for the tag).
const notes = read(`docs/release-notes/${config.version}.md`);
const readme = read("README.md");
const smoke = read("scripts/bundle-smoke.sh");

describe("the desktop app starts on every supported machine", () => {
  it("R-3.6.137: macOS is signed ad hoc, Windows embeds the WebView2 bootstrapper", () => {
    expect(config.bundle.macOS?.signingIdentity).toBe("-");
    expect(config.bundle.windows?.webviewInstallMode).toEqual({ type: "embedBootstrapper" });
  });

  it("R-3.6.137: releases build Linux on Ubuntu 22.04 and macOS for Apple silicon only", () => {
    expect(release).toMatch(/- os: ubuntu-22\.04\n\s+bundles: deb,rpm,appimage/);
    expect(release).not.toMatch(/- os: ubuntu-24\.04\n\s+bundles: deb/);
    // Product owner 2026-12-11: Intel Macs are no longer supported.
    expect(release).toMatch(/- os: macos-15\n\s+bundles: app,dmg\n\s+target: aarch64-apple-darwin\n/);
    expect(release).not.toMatch(/universal-apple-darwin|x86_64-apple-darwin/);
    expect(release).toContain("rustup target add aarch64-apple-darwin\n");
    expect(release).toContain('${TARGET:+--target "$TARGET"}');
  });

  // Decision 2026-12-11-a-version-tag-drafts-a-github-release-with-every-download: a `v*` tag
  // drafts a release with the downloads, only after every bundle passed its checks; nothing else
  // in the workflow may write, and a run started by hand publishes nothing.
  it("R-3.6.138: a version tag drafts a release with every download, after every check", () => {
    const at = release.indexOf("\n  publish:\n");
    expect(at).toBeGreaterThan(0);
    const job = release.slice(at, release.indexOf("\n  # ", at + 1));
    expect(job).toContain("if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')");
    // The update signatures too (decision 2026-12-11-the-update-key-is-given-to-one-signing-job-in-a-tag-only-env).
    expect(job).toContain("needs: [desktop, cli-static, sign]");
    expect(job).toContain("permissions:\n      contents: write");
    expect(release.match(/contents: write/g)).toHaveLength(1);
    expect(release).toMatch(/^permissions:\n {2}contents: read$/m);
    expect(job).toContain('[ "$version" = "$app" ]');
    expect(job).toContain('pattern: "{desktop-*,cli-*,update-signatures}"');
    // The bundles arrive in their own folders (deb/, dmg/ …): flattened first, a name clash refused.
    expect(job).toContain("find dist -type f ! -name '*.sha256' -print");
    expect(job).toContain('echo "two downloads named $name"');
    expect(job).toContain("sha256sum -- * > SHA256SUMS");
    expect(job).toContain("gh release create \"$TAG\" files/* --draft --verify-tag");
    // E6: the job that can write installs node alone, and no workflow step restores a mise tool
    // cache that check.yml's jobs (which run third-party build code) could have written.
    expect(job).toContain("install_args: node");
    const mise = release.match(/uses: jdx\/mise-action@[^\n]*\n(\s+with:\n(\s{10}[^\n]*\n)+)/g) ?? [];
    expect(mise.length).toBeGreaterThanOrEqual(4);
    for (const step of mise) expect(step).toContain("cache: false");
    // Every download the release names is one a desktop or CLI job uploads.
    for (const kind of ["deb", "rpm", "appimage", "dmg", "msi"]) expect(release).toContain(`/${kind}/*.`);
  });

  it("R-3.6.137: release.yml fails unless the macOS app's signature verifies", () => {
    // The checks live in scripts/bundle-smoke-macos.sh, which release.yml's macOS step runs as
    // `make bundle-smoke` on the app it built (R-3.6.138, as revised 2026-12-11).
    const macSmoke = read("scripts/bundle-smoke-macos.sh");
    expect(macSmoke).toContain('codesign --verify --deep --strict --verbose=2 "$app"');
    expect(macSmoke).toContain('grep -q "Signature=adhoc"');
    expect(macSmoke).toContain("\nwant=arm64\n");
    const step = release.slice(release.indexOf("Starts on a clean machine (macOS, from the dmg"));
    expect(step.slice(0, step.indexOf("- name:"))).toMatch(/if: runner\.os == 'macOS'\n\s+env:\n\s+BUNDLE_TARGET: \$\{\{ matrix\.target \}\}\n\s+run: make bundle-smoke\n/);
    // The OS is `BUNDLE_OS` (`uname -s` by default) since the review of 2026-12-11 kept release.yml's
    // matrix equal to the Makefile through `make print-BUNDLE_FORMATS BUNDLE_OS=...` (scripts/setup.test.sh).
    expect(read("Makefile")).toMatch(/^BUNDLE_OS \?= \$\(shell uname -s\)\n/m);
    expect(read("Makefile")).toMatch(/^ifeq \(\$\(BUNDLE_OS\),Darwin\)\nBUNDLE_FORMATS := app,dmg\nBUNDLE_SMOKE := sh scripts\/bundle-smoke-macos\.sh\n/m);
  });

  it("E6: release.yml fails unless the embedded WebView2 bootstrapper is signed by Microsoft, before the msi is installed or kept", () => {
    const check = release.indexOf("Check the embedded WebView2 bootstrapper (Windows)");
    expect(check).toBeGreaterThan(release.indexOf("Build the bundles"));
    expect(check).toBeLessThan(release.indexOf("Starts on a clean machine (Windows, from the msi)"));
    const step = release.slice(check, release.indexOf("- name:", check));
    expect(step).toContain("-Filter 'MicrosoftEdgeWebview2Setup.exe'");
    expect(step).toContain('if ($found.Count -eq 0) { throw');
    expect(step).toContain("if ($signature.Status -ne 'Valid') { throw");
    expect(step).toContain("-notmatch '(^|, )O=Microsoft Corporation(,|$)') { throw");
  });

  it("R-3.6.138: every bundle is started on a clean machine before it is kept", () => {
    expect(release).toContain("make bundle-smoke");
    expect(release).toContain("Starts on a clean machine (macOS, from the dmg)");
    expect(release).toContain("Starts on a clean machine (Windows, from the msi)");
    // The checks come before the upload, so a bundle that doesn't start is never kept.
    const upload = release.indexOf("actions/upload-artifact", release.indexOf("Starts on a clean machine (Windows"));
    expect(upload).toBeGreaterThan(release.indexOf("Starts on a clean machine (Linux distributions)"));
    for (const image of ["ubuntu:22.04", "ubuntu:24.04", "debian:12", "fedora:", "archlinux:"]) expect(smoke).toContain(image);
  });

  it("R-3.6.139: the shell's help link is the help page in the repository", () => {
    const start = read("app/src-tauri/src/start.rs");
    const url = /pub const HELP_URL: &str =\s*"([^"]+)"/.exec(start)?.[1] ?? "";
    expect(url).toBe("https://github.com/chaordic-io/allmend/blob/main/docs/help/if-allmend-doesnt-start.md");
    expect(existsSync(join(root, "docs/help/if-allmend-doesnt-start.md"))).toBe(true);
    expect(config.app.windows.find((w) => w.label === "main")?.create).toBe(false);
  });

  it("R-3.6.140: the help page gives each system's steps, as built", () => {
    for (const step of ["Privacy & Security", "Open Anyway", "More info", "Run anyway", "sudo apt install ./", "sudo dnf install ./", "dpkg -i", "--appimage-extract-and-run", "Ubuntu 22.04", "Debian 12", "WebView2"]) {
      expect(help).toContain(step);
    }
    expect(help).toContain('signed "ad hoc"');
    expect(help).toContain("not notarized");
    expect(help).toContain("installer is not signed");
  });

  it("R-3.6.140: the release notes and the README point to the help page and claim no more signing than there is", () => {
    for (const text of [notes, readme]) {
      expect(text).toContain("if-allmend-doesnt-start.md");
      expect(text).toContain("ad hoc");
      expect(text).toContain("not notarized");
    }
    expect(notes).toContain(`sudo apt install ./Allmend_${config.version}_amd64.deb`);
    expect(notes).toContain(`sudo dnf install ./Allmend-${config.version}-1.x86_64.rpm`);
  });
});

describe("the check runs on branches, the release on version tags", () => {
  // Product owner, 2026-12-14: a tag push ran the check a second time on a commit main's push
  // had already checked.
  it("check.yml's push trigger names branches only, so a tag push doesn't start it", () => {
    const check = read(".github/workflows/check.yml");
    expect(check).toMatch(/\n {2}push:\n(?: {4}#.*\n)* {4}branches: \["\*\*"\]\n/);
    expect(check).not.toMatch(/\n {4}tags:/);
    expect(release).toMatch(/\n {2}push:\n {4}tags: \["v\*"\]\n/);
  });

  // E6: as a tag push runs no check, the release signs and drafts only a commit on main, whose
  // push ran the gate.
  it("release.yml signs and drafts a tag only when its commit is on main", () => {
    const job = /\n {2}on-main:\n((?: {4}.*\n|\n)*)/.exec(release)?.[1] ?? "";
    expect(job).toContain("fetch-depth: 0");
    expect(job).toContain('git merge-base --is-ancestor "$GITHUB_SHA" origin/main ||');
    expect(job).toContain("exit 1");
    expect(release).toMatch(/\n {2}sign:\n(?: {4}.*\n)*? {4}needs: \[[^\]]*\bon-main\b/);
    // The draft waits for the signing, and so for this too.
    expect(release).toMatch(/\n {2}publish:\n(?: {4}.*\n)*? {4}needs: \[[^\]]*\bsign\b/);
  });
});
