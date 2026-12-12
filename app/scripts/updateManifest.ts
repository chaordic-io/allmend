// SPDX-License-Identifier: AGPL-3.0-or-later
// `latest.json`, the file the app's updater asks for (R-3.6.168; docs/proposals/auto-update.md;
// app/src-tauri/src/update.rs): the release's version, its notes, and for each platform that
// updates in place the download's address and its signature. release.yml's publish job writes it
// from the downloads it attaches; the app asks for it at
// https://github.com/<repo>/releases/latest/download/latest.json, which GitHub serves from the
// latest published release (never a draft or pre-release).
//
// Every platform must be there, each update file once with its `.sig`, and every signature bound
// to the release's version (`tauri signer sign --app-version`, which the app's
// `requireSignedVersion` asks for): anything else fails, so no release goes out whose updates the
// app would refuse.
//
// Run (from the repository's root): node app/scripts/updateManifest.ts <folder> <tag> <owner/repo> <notes.md>

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Each update file, by how its name ends, and the updater's entries for it (`{os}-{arch}` and `{os}-{arch}-{bundle}`). */
export const UPDATE_FILES: readonly { readonly suffix: string; readonly platforms: readonly string[] }[] = [
  { suffix: ".AppImage", platforms: ["linux-x86_64", "linux-x86_64-appimage"] },
  { suffix: ".app.tar.gz", platforms: ["darwin-aarch64", "darwin-aarch64-app"] },
  { suffix: ".msi", platforms: ["windows-x86_64", "windows-x86_64-msi"] },
];

export interface Manifest {
  readonly version: string;
  readonly notes: string;
  readonly pub_date: string;
  readonly platforms: Readonly<Record<string, { readonly url: string; readonly signature: string }>>;
}

/** The version a signature (its `.sig` file's text, base64) is bound to, from its trusted comment; null when it isn't. */
export function signedVersion(signature: string): string | null {
  const text = Buffer.from(signature.trim(), "base64").toString("utf8");
  const comment = text.split("\n").find((line) => line.startsWith("trusted comment: "));
  const version = comment?.split("\t").find((field) => field.startsWith("version:"));
  return version === undefined ? null : version.slice("version:".length);
}

/**
 * The manifest of the release `tag` of `repo` from the `files` in its folder, each `.sig` read by
 * `readSignature`.
 *
 * @throws when a platform's update file is missing or twice, has no `.sig`, or its signature
 * isn't bound to the version.
 */
export function manifest(files: readonly string[], readSignature: (name: string) => string, tag: string, repo: string, notes: string, date: Date): Manifest {
  if (!/^v\d+\.\d+\.\d+$/.test(tag)) throw new Error(`not a version tag: ${tag}`);
  const version = tag.slice(1);
  const platforms: Record<string, { url: string; signature: string }> = {};
  for (const { suffix, platforms: names } of UPDATE_FILES) {
    const found = files.filter((name) => name.endsWith(suffix));
    if (found.length !== 1) throw new Error(`expected one ${suffix} update, found ${found.length === 0 ? "none" : found.join(", ")}`);
    const name = found[0] ?? "";
    if (!files.includes(`${name}.sig`)) throw new Error(`${name} has no ${name}.sig`);
    const signature = readSignature(`${name}.sig`).trim();
    const signed = signedVersion(signature);
    if (signed !== version) throw new Error(`${name}.sig is signed for ${signed ?? "no version"}, not ${version}`);
    const url = `https://github.com/${repo}/releases/download/${tag}/${encodeURIComponent(name)}`;
    for (const platform of names) platforms[platform] = { url, signature };
  }
  return { version, notes, pub_date: date.toISOString(), platforms };
}

if (process.argv[1]?.endsWith("updateManifest.ts") === true) {
  const [folder, tag, repo, notesFile] = process.argv.slice(2);
  if (folder === undefined || tag === undefined || repo === undefined || notesFile === undefined) {
    process.stderr.write("usage: node app/scripts/updateManifest.ts <folder> <tag> <owner/repo> <notes.md>\n");
    process.exit(2);
  }
  const written = manifest(readdirSync(folder), (name) => readFileSync(join(folder, name), "utf8"), tag, repo, readFileSync(notesFile, "utf8").trim(), new Date());
  writeFileSync(join(folder, "latest.json"), `${JSON.stringify(written, null, 2)}\n`);
  process.stdout.write(`latest.json: ${written.version}, ${Object.keys(written.platforms).join(", ")}\n`);
}
