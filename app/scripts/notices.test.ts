// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.145: THIRD-PARTY-NOTICES.txt, written at bundle time (scripts/notices.ts) and carried by
// every bundle; the server image carries its own (R-3.8.19). The whole run, cargo-about and `cargo tree` included, is `make notices-check` in
// the gate; these test its parts and the configuration around it.
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { allowList, EXCEPTIONS } from "./licences";
import {
  aboutTargets,
  IMAGE_PROGRAMS,
  IMAGE_TARGETS,
  licenceFiles,
  NOTICES_FILE,
  NOTICES_OUT,
  packageName,
  programTargets,
  PROGRAMS,
  readPackages,
  render,
  repositoryUrl,
  rustNotices,
  shipment,
  shipmentArg,
  shippedPackages,
  treeCrates,
  unlisted,
  WASM_TARGET,
  type NpmPackage,
} from "./notices";

// The app's folder. Under jsdom `URL` is jsdom's, which `fileURLToPath` does not take, so the
// path is made from this file's own.
const APP = resolve(fileURLToPath(import.meta.url), "../..");
const read = (f: string) => readFileSync(resolve(APP, f), "utf8");

/** about.toml's `accepted` list. */
function accepted(toml: string): string[] {
  const list = /^accepted\s*=\s*\[([\s\S]*?)^\]/m.exec(toml)?.[1] ?? "";
  return [...list.replace(/#.*$/gm, "").matchAll(/"([^"]+)"/g)].map((m) => m[1] ?? "");
}

describe("the configuration", () => {
  it("cargo-about accepts exactly the licences deny.toml allows", () => {
    expect(accepted(read("../about.toml")).sort()).toEqual([...allowList(read("../deny.toml"))].sort());
  });

  it("cargo-about looks at every platform a desktop bundle is built for", () => {
    const targets = aboutTargets(read("../about.toml"));
    // Exactly those: macOS is Apple silicon only (product owner 2026-12-11, R-3.6.137).
    expect([...targets].sort()).toEqual(["aarch64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"]);
    expect(() => aboutTargets("accepted = []\n")).toThrow(/targets/);
  });

  it("covers every Rust program a bundle holds, the WebAssembly modules of the web build included", () => {
    // Every Cargo package the web build aliases (vite.config.ts) is compiled into the dist every
    // bundle embeds, so its crates need their notices like the native programs'.
    const vite = read("vite.config.ts");
    const aliased = [...vite.matchAll(/"@[^"]+": fileURLToPath\(new URL\("\.\.\/(crates\/[^"]+)", import\.meta\.url\)\)/g)].map((m) => `${m[1] ?? ""}/Cargo.toml`);
    expect(aliased).toEqual(expect.arrayContaining(["crates/vault-wasm/Cargo.toml", "crates/pdf-wasm/Cargo.toml"]));
    for (const manifest of aliased) expect(PROGRAMS).toContainEqual(expect.objectContaining({ manifest, build: "wasm" }));
    // The desktop programs: the app and the CLI beside it.
    expect(PROGRAMS).toContainEqual({ manifest: "app/src-tauri/Cargo.toml", name: "vault-app", build: "native" });
    expect(PROGRAMS).toContainEqual({ manifest: "crates/vault-cli/Cargo.toml", name: "vault-cli", build: "native" });
    // Each program's name is its manifest's package name.
    for (const p of PROGRAMS) expect(read(`../${p.manifest}`)).toMatch(new RegExp(`^name = "${p.name}"$`, "m"));
    // The WebAssembly modules are resolved for the target their build compiles them for (`make
    // wasm`, which the adapters' `build:wasm` script runs).
    const wasmPkg = JSON.parse(read("../crates/vault-wasm/js/package.json")) as { scripts: Record<string, string> };
    expect(wasmPkg.scripts["build:wasm"]).toBe("make -C ../../.. wasm");
    expect(read("../Makefile")).toContain(`\nwasm: tools $(WASM_JS_DEPS)\n\tcargo build -p vault-wasm -p pdf-wasm --profile wasm-release --target ${WASM_TARGET} --locked\n`);
  });

  it("resolves native programs for the bundles' platforms and the WebAssembly modules for wasm32", () => {
    const native = aboutTargets(read("../about.toml"));
    expect(programTargets("native", native)).toEqual(native);
    expect(programTargets("wasm", native)).toEqual([WASM_TARGET]);
    expect(native).not.toContain(WASM_TARGET);
  });

  it("every bundle writes the notices first and carries them as a resource under the name the shell opens", () => {
    const bundle = JSON.parse(read("src-tauri/tauri.bundle.json")) as { build: { beforeBuildCommand: string }; bundle: { resources: Record<string, string> } };
    expect(bundle.build.beforeBuildCommand).toContain("node scripts/notices.ts");
    expect(bundle.bundle.resources).toEqual({ [NOTICES_OUT.replace(/^src-tauri\//, "")]: NOTICES_FILE });
    // The shell's name for it (app/src-tauri/src/notices.rs).
    expect(read("src-tauri/src/notices.rs")).toContain(`pub const NOTICES_FILE: &str = "${NOTICES_FILE}";`);
    // `make bundles` and every release bundle are built with that configuration.
    expect(read("../Makefile")).toMatch(/^bundles:[^\n]*\n(?:\t[^\n]*\n)*\t[^\n]*npx tauri build [^\n]*--config src-tauri\/tauri\.bundle\.json/m);
    expect(read("../.github/workflows/release.yml")).toMatch(/npx tauri build --bundles \$\{\{ matrix\.bundles \}\}[^\n]*--config src-tauri\/tauri\.bundle\.json/);
    // Release builds look for them in the deb, the AppImage, the macOS app and the installed msi.
    const release = read("../.github/workflows/release.yml");
    // The whole listing read (`grep … >/dev/null`, not `grep -q`): under pipefail `grep -q` closed the
    // pipe on `tar` and failed the release at random (decision
    // 2026-12-19-no-reader-that-stops-early-ends-a-pipe-under-pipefail).
    expect(release).toContain("dpkg-deb -c \"$OUT\"/deb/*.deb | grep '/THIRD-PARTY-NOTICES\\.txt$' >/dev/null");
    // The macOS app's in scripts/bundle-smoke-macos.sh, which release.yml runs (R-3.6.138).
    expect(read("../scripts/bundle-smoke-macos.sh")).toContain('test -s "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"');
    expect(release).toContain("if (-not (Test-Path (Join-Path $dir 'THIRD-PARTY-NOTICES.txt')))");
    // The gate generates and checks them: in its first pass, side by side with the other untimed
    // checks (decision 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone).
    const makefile = read("../Makefile");
    expect(makefile).toMatch(/^check:\n\t\$\(MAKE\) [^\n]* check-parallel$/m);
    expect(makefile).toMatch(/^check-parallel:.* notices-check /m);
  });

  it("the server image ships its own, for the server and the web app it serves (R-3.8.19)", () => {
    const dockerfile = read("../deploy/allmend-server/Dockerfile");
    // The server, built as the image's build stage builds it.
    expect(dockerfile).toContain("cargo build --locked --release -p allmend-server");
    expect(IMAGE_PROGRAMS).toContainEqual({ manifest: "crates/allmend-server/Cargo.toml", name: "allmend-server", build: "native" });
    // Every WebAssembly module the image's wasm stage builds into the web app, and nothing else.
    const wasm = /cargo build --locked ((?:-p \S+ )+)--profile wasm-release --target (\S+)/.exec(dockerfile);
    expect(wasm?.[2]).toBe(WASM_TARGET);
    const modules = [...(wasm?.[1] ?? "").matchAll(/-p (\S+)/g)].map((m) => m[1] ?? "");
    expect(modules.length).toBeGreaterThan(0);
    expect(IMAGE_PROGRAMS.filter((p) => p.build === "wasm").map((p) => p.name).sort()).toEqual([...modules].sort());
    expect(IMAGE_PROGRAMS.filter((p) => p.build === "native").map((p) => p.name)).toEqual(["allmend-server"]);
    for (const p of IMAGE_PROGRAMS) expect(read(`../${p.manifest}`)).toMatch(new RegExp(`^name = "${p.name}"$`, "m"));
    // Written in its notices stage with the cargo-about mise.toml pins, and copied beside LICENSE and NOTICE.
    const pinned = /^"github:EmbarkStudios\/cargo-about" = "([^"]+)"/m.exec(read("../mise.toml"))?.[1];
    expect(pinned).toBeDefined();
    // Its binary needs the `cli` feature: without it `cargo install` builds none and still succeeds.
    expect(dockerfile).toContain(`cargo install --locked cargo-about --features cli --version ${pinned ?? ""} --root /usr/local`);
    expect(dockerfile).toContain(`cargo about --version | grep -q '^cargo-about ${(pinned ?? "").replaceAll(".", "\\.")}$'`);
    expect(dockerfile).toContain(`node scripts/notices.ts --for image --out /out/${NOTICES_FILE}`);
    expect(dockerfile).toContain(`COPY --from=notices /out/${NOTICES_FILE} /usr/share/doc/allmend-server/${NOTICES_FILE}`);
    expect(dockerfile).toContain("COPY LICENSE NOTICE /usr/share/doc/allmend-server/");
    // The gate checks the image's as well as the bundles', and the smoke looks for it in the image.
    expect(read("../Makefile")).toMatch(/^notices-check:[^\n]*\n\t[^\n]*node scripts\/notices\.ts --check && node scripts\/notices\.ts --check --for image$/m);
    expect(read("../deploy/smoke.sh")).toContain(`docker cp "$cid:/usr/share/doc/allmend-server/${NOTICES_FILE}"`);
  });

  it("resolves the image's server for its Linux platforms, and the bundles' programs for theirs", () => {
    const toml = read("../about.toml");
    expect([...IMAGE_TARGETS].sort()).toEqual(["aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"]);
    expect(shipment("image", toml)).toEqual({ programs: IMAGE_PROGRAMS, native: IMAGE_TARGETS });
    expect(shipment("bundle", toml)).toEqual({ programs: PROGRAMS, native: aboutTargets(toml) });
    expect(shipmentArg(["--check"])).toBe("bundle");
    expect(shipmentArg(["--for", "image", "--out", "x"])).toBe("image");
    expect(shipmentArg(["--for", "bundle"])).toBe("bundle");
    expect(() => shipmentArg(["--for", "server"])).toThrow(/bundle or image, not server/);
    expect(() => shipmentArg(["--for"])).toThrow(/not nothing/);
  });

  it("the macOS dmg and the Windows installer ask no licence agreement; the app carries the LICENSE instead", () => {
    // Product owner 2026-12-11: "no license prompt necessary", "Windows installer should also not
    // show license". Tauri shows bundle.licenseFile as the dmg's licence agreement and the msi's
    // licence page; each OS's config (merged over tauri.conf.json there) removes it and installs
    // the AGPL text with the app, where the notices point to it.
    for (const os of ["macos", "windows"]) {
      const conf = JSON.parse(read(`src-tauri/tauri.${os}.conf.json`)) as { bundle: { licenseFile: string | null; resources: Record<string, string> } };
      expect(conf.bundle.licenseFile).toBeNull();
      expect(conf.bundle.resources).toEqual({ "../../LICENSE": "LICENSE" });
    }
    expect(read("src-tauri/tauri.conf.json")).toContain('"licenseFile": "../../LICENSE"');
    // The Mac smoke checks both on the built bundle.
    const smoke = read("../scripts/bundle-smoke-macos.sh");
    expect(smoke).toContain('grep -q "GNU AFFERO GENERAL PUBLIC LICENSE" "$app/Contents/Resources/LICENSE"');
    expect(smoke).toContain('hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$dmg" </dev/null');
    // And the Windows release checks the installed LICENSE.
    expect(read("../.github/workflows/release.yml")).toContain("Join-Path $dir 'LICENSE') -Pattern 'GNU AFFERO GENERAL PUBLIC LICENSE'");
  });

  it("the README and the release notes claim what is built", () => {
    for (const text of [read("../README.md"), read("../docs/release-notes/0.1.0.md")]) {
      expect(text).toContain(`\`${NOTICES_FILE}\``);
      expect(text).toContain("Settings → About Allmend");
    }
  });

  it("the written file is never committed", () => {
    expect(read("../.gitignore")).toContain("app/src-tauri/notices/");
  });
});

const about = (crates: [string, string, string | null][], licences: { id: string; text: string; usedBy: [string, string][] }[]) =>
  JSON.stringify({
    overview: [],
    crates: crates.map(([name, version, license]) => ({ package: { name, version, license }, license })),
    licenses: licences.map((l) => ({ id: l.id, name: `${l.id} licence`, text: l.text, used_by: l.usedBy.map(([name, version]) => ({ crate: { name, version } })) })),
  });

describe("rustNotices", () => {
  it("merges the runs: each crate and each licence text once, with every crate that uses it", () => {
    const app = about(
      [["serde", "1.0.0", "MIT OR Apache-2.0"], ["ring", "0.17.0", null]],
      [
        { id: "MIT", text: "MIT text\n", usedBy: [["serde", "1.0.0"]] },
        { id: "ISC", text: "ISC text", usedBy: [["ring", "0.17.0"]] },
      ],
    );
    const cli = about([["serde", "1.0.0", "MIT OR Apache-2.0"], ["clap", "4.0.0", "MIT"]], [{ id: "MIT", text: " MIT text", usedBy: [["clap", "4.0.0"], ["serde", "1.0.0"]] }]);
    const rust = rustNotices([app, cli]);
    expect(rust.crates.map((c) => `${c.name} ${c.version} ${c.licence ?? "-"}`)).toEqual(["clap 4.0.0 MIT", "ring 0.17.0 -", "serde 1.0.0 MIT OR Apache-2.0"]);
    expect(rust.texts).toEqual([
      { id: "ISC", name: "ISC licence", text: "ISC text", usedBy: ["ring 0.17.0"] },
      { id: "MIT", name: "MIT licence", text: "MIT text", usedBy: ["clap 4.0.0", "serde 1.0.0"] },
    ]);
  });

  it("keeps two texts of one licence apart (their copyright lines differ)", () => {
    const rust = rustNotices([about([], [{ id: "MIT", text: "Copyright A", usedBy: [["a", "1.0.0"]] }, { id: "MIT", text: "Copyright B", usedBy: [["b", "1.0.0"]] }])]);
    expect(rust.texts.map((t) => t.text)).toEqual(["Copyright A", "Copyright B"]);
  });
});

describe("treeCrates", () => {
  it("reads `cargo tree --prefix none --format {p}`, leaving out the workspace's own crates and repeats", () => {
    const output = [
      "vault-app v0.1.0 (/home/me/allmend/app/src-tauri)",
      "serde v1.0.229",
      "vault-core v0.1.0 (C:\\Users\\me\\allmend\\crates\\vault-core)",
      "serde v1.0.229 (*)",
      "windows-sys v0.59.0",
      "",
      "[build-dependencies]",
      "cc v1.2.0",
    ].join("\n");
    expect(treeCrates(output)).toEqual(["cc 1.2.0", "serde 1.0.229", "windows-sys 0.59.0"]);
  });
});

const lock = (packages: Record<string, object>) => JSON.stringify({ lockfileVersion: 3, packages: { "": { name: "app" }, ...packages } });

describe("shippedPackages", () => {
  it("takes the production packages a web page's bundle can hold", () => {
    const shipped = shippedPackages(
      lock({
        "node_modules/react": { version: "19.3.1", license: "MIT" },
        "node_modules/@codemirror/view": { version: "6.0.0", license: "MIT" },
        "node_modules/katex/node_modules/commander": { version: "8.3.0", license: "MIT" },
        "node_modules/vitest": { version: "5.1.0", license: "MIT", dev: true },
        "node_modules/@vault-wasm/js": { resolved: "../crates/vault-wasm/js", link: true },
        "node_modules/@napi-rs/canvas-linux-x64-gnu": { version: "1.1.1", license: "MIT", os: ["linux"], cpu: ["x64"], optional: true },
        "node_modules/elkjs": { version: "0.12.1", license: "EPL-2.0 OR GPL-3.0-or-later" },
        "node_modules/aliased": { name: "real-name", version: "1.0.0", license: "ISC" },
      }),
      EXCEPTIONS,
    );
    expect(shipped.map((s) => `${s.component.name} ${s.component.version}`)).toEqual(["react 19.3.1", "@codemirror/view 6.0.0", "commander 8.3.0", "real-name 1.0.0"]);
    // elkjs never ships (licences.ts: vite.config.ts stubs it out); another version would be listed.
    const newer = shippedPackages(lock({ "node_modules/elkjs": { version: "0.13.0", license: "EPL-2.0 OR GPL-3.0-or-later" } }), EXCEPTIONS);
    expect(newer.map((s) => s.component.name)).toEqual(["elkjs"]);
    expect(() => shippedPackages(JSON.stringify({ lockfileVersion: 1 }), EXCEPTIONS)).toThrow(/packages/);
  });

  it("names a package by what follows its last node_modules/", () => {
    expect(packageName("node_modules/@a/b")).toBe("@a/b");
    expect(packageName("node_modules/x/node_modules/y")).toBe("y");
  });
});

describe("licence files", () => {
  it("are LICENSE, LICENCE, COPYING and NOTICE, with any extension and case", () => {
    expect(licenceFiles(["LICENSE", "license.md", "LICENCE-MIT", "COPYING.txt", "NOTICE", "README.md", "licensed.js", "package.json"])).toEqual([
      "COPYING.txt",
      "LICENCE-MIT",
      "LICENSE",
      "NOTICE",
      "license.md",
    ]);
  });

  it("are read from each installed package; a package without one, or not installed, fails", () => {
    const root = mkdtempSync(join(tmpdir(), "notices-"));
    mkdirSync(join(root, "node_modules", "a"), { recursive: true });
    writeFileSync(join(root, "node_modules", "a", "LICENSE"), "MIT License\nCopyright A\n");
    mkdirSync(join(root, "node_modules", "a", "licenses"));
    const a = { path: "node_modules/a", component: { name: "a", version: "1.0.0", licence: "MIT" } };
    expect(readPackages(root, [a])).toEqual([{ name: "a", version: "1.0.0", licence: "MIT", files: [{ name: "LICENSE", text: "MIT License\nCopyright A" }] }]);
    mkdirSync(join(root, "node_modules", "b"));
    const b = { path: "node_modules/b", component: { name: "b", version: "2.0.0", licence: "MIT" } };
    expect(() => readPackages(root, [b])).toThrow(/b@2\.0\.0 ships no licence file/);
    expect(() => readPackages(root, [{ ...b, path: "node_modules/c" }])).toThrow(/not installed/);
  });
});

describe("render", () => {
  const rust = rustNotices([about([["serde", "1.0.0", "MIT OR Apache-2.0"]], [{ id: "MIT", text: "MIT text", usedBy: [["serde", "1.0.0"]] }])]);
  const react: NpmPackage = { name: "react", version: "19.3.1", licence: "MIT", files: [{ name: "LICENSE", text: "Copyright Meta" }] };

  it("lists every crate and package, then each licence text with what it covers", () => {
    const notices = render("0.1.0", "https://example.org/allmend", rust, [react, react]);
    expect(notices).toContain("Allmend 0.1.0: third-party notices");
    expect(notices).toContain("source code: https://example.org/allmend");
    expect(notices).toContain("- serde 1.0.0 (MIT OR Apache-2.0)\n");
    // A package two lockfiles share is listed once.
    expect(notices.match(/^- react 19\.3\.1 \(MIT\)$/gm)).toHaveLength(1);
    expect(notices).toContain("MIT licence (MIT)\nUsed by: serde 1.0.0");
    expect(notices).toContain("react 19.3.1: LICENSE");
    expect(notices).toContain("Copyright Meta");
    expect(unlisted(notices, ["serde 1.0.0", "react 19.3.1", "left-out 1.0.0"])).toEqual(["left-out 1.0.0"]);
  });

  it("lists whatever it is given, so the check finds nothing missing", () => {
    const name = fc.stringMatching(/^[a-z@][a-z0-9_./-]{0,20}$/);
    const version = fc.stringMatching(/^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}(-[a-z0-9.]{1,8})?$/);
    fc.assert(
      fc.property(fc.array(fc.tuple(name, version)), fc.array(fc.tuple(name, version)), (crates, packages) => {
        const r = rustNotices([about(crates.map(([n, v]) => [n, v, "MIT"]), [])]);
        const npm = packages.map(([n, v]): NpmPackage => ({ name: n, version: v, licence: null, files: [{ name: "LICENSE", text: "x" }] }));
        const notices = render("0.1.0", "https://example.org", r, npm);
        expect(unlisted(notices, [...crates, ...packages].map(([n, v]) => `${n} ${v}`))).toEqual([]);
      }),
    );
  });

  it("names the source by the web address of package.json's repository", () => {
    expect(repositoryUrl("git+https://github.com/chaordic-io/allmend.git")).toBe("https://github.com/chaordic-io/allmend");
    expect(repositoryUrl((JSON.parse(read("package.json")) as { repository: { url: string } }).repository.url)).toBe("https://github.com/chaordic-io/allmend");
  });
});
