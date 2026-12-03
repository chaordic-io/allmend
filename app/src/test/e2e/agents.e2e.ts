// SPDX-License-Identifier: AGPL-3.0-or-later
// Connect through the real engine (R-3.6.75 to R-3.6.78; docs/proposals/agents-in-the-app.md
// §3.2): a file row (Cursor, `~/.cursor/mcp.json`) in a home folder of the journey's own, its
// review diff, Connect writing only our `mcpServers` entry, and Disconnect removing only that.
// Desktop only: the web build has no connect engine.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "./fixtures";

const DIALOG = { role: "dialog", name: "Connect an agent" } as const;

/** Another server the user set up by hand: Connect and Disconnect must leave it as it is. */
const OTHER = { command: "other-server", args: ["--flag"] };

/** `text` matched literally in a RegExp (a Windows path holds backslashes). */
function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

interface McpFile {
  readonly mcpServers: Record<string, { readonly command: string; readonly args: readonly string[] }>;
}

test("R-3.6.76, R-3.6.77: Connect adds only our entry to Cursor's mcp.json, and Disconnect removes only it", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the web build connects no agent (R-3.6.78)");
  const home = mkdtempSync(join(tmpdir(), "allmend-e2e-home-"));
  try {
    const file = join(home, ".cursor", "mcp.json");
    mkdirSync(join(home, ".cursor"));
    // The folder makes Cursor "found on this computer" (R-3.6.75).
    writeFileSync(file, `${JSON.stringify({ mcpServers: { other: OTHER } }, null, 2)}\n`);
    const read = () => JSON.parse(readFileSync(file, "utf8")) as McpFile;
    const { app } = await launch({ home });

    await app.click({ role: "link", name: "Settings" });
    await app.waitFor({ role: "region", name: "Agents" });
    await app.click({ role: "button", name: "Connect an agent" });
    await app.waitFor(DIALOG);
    await app.click({ role: "button", name: "Cursor Found on this computer", within: DIALOG });
    // The engine's home is the journey's own before anything is written: the row names the file
    // there, never the developer's own.
    await app.click({ role: "button", name: new RegExp(`^Connect Adds Allmend to ${escapeRegExp(file)}\\. `), within: DIALOG });
    await app.waitFor({ role: "heading", name: "Name and access", within: DIALOG });
    expect(await app.exists({ role: "radio", name: "Can edit" })).toBe(true);
    await app.click({ role: "button", name: "Review", within: DIALOG });
    await app.waitFor({ role: "heading", name: "Review the change", within: DIALOG });
    // The diff as text: our entry added, nothing secret.
    await app.waitForText(/\+ "allmend-[a-z0-9-]+": \{/);
    await app.waitForText("Nothing secret is written: the setup names a program and a folder on this computer.");
    expect(read()).toEqual({ mcpServers: { other: OTHER } });
    await app.click({ role: "button", name: "Connect", within: DIALOG });
    await app.waitFor({ role: "heading", name: "Waiting for Cursor…", within: DIALOG });

    const connected = read();
    const ours = Object.keys(connected.mcpServers).filter((key) => key.startsWith("allmend-"));
    expect(ours).toHaveLength(1);
    const server = ours[0] ?? "";
    expect(connected.mcpServers["other"]).toEqual(OTHER);
    expect(connected.mcpServers[server]?.args).toEqual(expect.arrayContaining(["mcp", "--vault", "--as", "agent:cursor"]));
    expect(connected.mcpServers[server]?.args).not.toContain("--read-only");

    await app.press("Escape");
    const row = { role: "listitem", name: /^Cursor / } as const;
    await app.waitFor(row);
    await app.click({ role: "button", name: "Disconnect", within: row });
    await expect.poll(() => Object.keys(read().mcpServers)).toEqual(["other"]);
    expect(read()).toEqual({ mcpServers: { other: OTHER } });
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
});
