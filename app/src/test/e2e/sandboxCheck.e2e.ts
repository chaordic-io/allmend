// SPDX-License-Identifier: AGPL-3.0-or-later
// "Check connection" for a sandbox (R-3.3.93; docs/spikes/2026-11-30-sandbox-mounts.md): the
// Connect dialog's sandbox steps start a check and show its code; `allmend check` run on the
// vault's folder (as a sandbox mounting it does) answers, and both the CLI and the dialog show
// the four lines passed. Then Settings → Agents' "Check for changes by other programs" (R-3.6.87).
// Desktop only: the web build connects no agent, and no CLI reaches its vault.
import { execFile } from "node:child_process";
import { readdirSync } from "node:fs";
import { promisify } from "node:util";
import { cliBinary, expect, test } from "./fixtures";

const DIALOG = { role: "dialog", name: "Connect an agent" } as const;
const RESULTS = { role: "list", name: "What the check found" } as const;

test("R-3.3.93: a sandbox's check passes on the vault's own folder, in the CLI and in the dialog", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the desktop app alone connects agents, and only its vault is a folder the CLI reaches");
  const launched = await launch();
  const { app } = launched;
  const root = launched.vault.root ?? "";
  expect(root).not.toBe("");

  // Settings → Agents → Connect an agent: each click waits for its target.
  await app.click({ role: "link", name: "Settings" });
  await app.click({ role: "button", name: "Connect an agent" });
  await app.click({ role: "button", name: /^Claude Code/, within: DIALOG });
  await app.click({ role: "button", name: /^Use in your sandbox/, within: DIALOG });
  await app.click({ role: "button", name: "Next", within: DIALOG });
  await app.waitFor({ role: "heading", name: "Use in your sandbox", within: DIALOG });
  await app.click({ role: "button", name: "Check connection", within: DIALOG });
  await app.waitFor({ role: "heading", name: "Check the sandbox’s connection", within: DIALOG });
  await app.waitForText(/allmend check --vault \/vault --code [A-Z2-9]{6}/, 15_000);
  const shown = await app.evaluate<string>("return Array.from(document.querySelectorAll('[role=dialog] pre'), (e) => e.textContent).join('\\n');");
  const code = /--code ([A-Z2-9]{6})/.exec(shown)?.[1];
  if (code === undefined) throw new Error(`no code in ${shown}`);
  await app.waitForText("Waiting for the sandbox to run the command…");

  // The sandbox mounts the vault's folder; here the CLI runs on it directly.
  const { stdout } = await promisify(execFile)(cliBinary, ["check", "--vault", root, "--code", code], { encoding: "utf8", timeout: 60_000 });
  expect(stdout).toMatch(/^✓ same vault\n✓ the agent's writes reach the app\n✓ locks shared\n✓ files owned by you\n/);

  await app.waitFor(RESULTS, 15_000);
  for (const line of ["Same vault", "The agent’s changes reach the app", "Write lock shared", "Files owned by you"]) {
    await app.waitForText(line);
  }
  await expect.poll(() => app.evaluate<number>("return document.querySelectorAll('.connect__result--pass').length;")).toBe(4);
  // Nothing of the check is left in the vault's root.
  expect(readdirSync(root).filter((name) => name.includes("probe"))).toEqual([]);
  await app.click({ role: "button", name: "Next: wait for the agent", within: DIALOG });
  await app.waitFor({ role: "heading", name: "Waiting for Claude Code…", within: DIALOG });
  await app.click({ role: "button", name: "Close", within: DIALOG });

  // R-3.6.87: the interval, chosen in Settings → Agents.
  const setting = { role: "combobox", name: "Check for changes by other programs" } as const;
  await app.waitFor(setting);
  // The selected option's label: a driver reads a <select>'s text as its value ("2"), not its label.
  const chosen = await app.evaluate<string>(
    "const s = Array.from(document.querySelectorAll('select[aria-labelledby]')).find((e) => document.getElementById(e.getAttribute('aria-labelledby') ?? '')?.textContent === 'Check for changes by other programs'); return s?.selectedOptions[0]?.textContent ?? '';",
  );
  expect(chosen).toBe("Every 2 seconds");
  await app.select(setting, "Off");
  await expect.poll(() => app.evaluate<string>("return localStorage.getItem('change-check') ?? '';")).toBe("0");
});
