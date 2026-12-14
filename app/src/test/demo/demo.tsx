// SPDX-License-Identifier: AGPL-3.0-or-later
// The screenshot page (test-only): the real app on the demo vault. Built by vite.demo.config.ts
// with the production content security policy, so screenshots also prove the UI runs under it.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../../App";
import "../../styles.css";
import { loadCoreWasm } from "../coreParse";
import type { NotePath } from "../../core/types";
import { createDemoCore, withAgents, withClosed, withContextPack, withHandoff } from "../demoData";
import { VAULT } from "../fakeCore";
import { createFakePlatform } from "../render";
import { loadMessages, type MessageKey } from "../../i18n/messages";
import { resolveLocale } from "../../i18n/locales";

const root = document.getElementById("root");
if (root === null) throw new Error("no #root");
const params = new URLSearchParams(window.location.search);
const languages = params.get("lang")?.split(",") ?? ["en-US"];
// The fake core parses with the real one (../coreParse.ts), which a browser loads first.
await loadCoreWasm();
const core = createDemoCore({ subtasks: true, claims: true });
// `?moved`: agent:claude took each task just before the person's write to it, as the core reports
// it (`held_before`), for the "moved underneath" notice (R-3.6.70).
if (params.has("moved")) {
  const answer = core.result;
  core.result = (ops) => ({ ...answer(ops), held_before: { by: ["agent:claude"], instance: "one", since: new Date().toISOString(), stale: false } });
}
// `?handoff`: a decision task, the task waiting on it, and an overwrite in the Changes feed
// (R-3.6.71, R-3.6.72).
if (params.has("handoff")) withHandoff(core);
// `?agentpage`: two agents on the Agents page, their changes in the feed and Claude as the Website
// note's last editor (R-3.6.82 to R-3.6.84); the address picks the page.
if (params.has("agentpage")) withAgents(core);
// `?give`: the agents, and a context pack for Today's "Pick a CMS" (R-3.6.85): its "…" menu has
// "Give this to an agent".
if (params.has("give")) {
  withAgents(core);
  withContextPack(core);
}
// `?closed`: a paused, a done and an archived project beside the demo's two (R-3.6.60).
if (params.has("closed")) withClosed(core, { kitchen: "Kitchen", trip: "Trip to Rome", birthday: "Plan a birthday" });
// The one field's mixed rows for "lan" (R-3.6.54): notes, then open tasks, then the commands.
const hit = (kind: "note" | "task", path: string, line: number, title: string) => ({ kind, vault: VAULT.id, path: path as NotePath, line, title, snippet: title, highlights: [], score: 1, task: null, page: null, more_pages: [] });
core.data.ranked["lan"] = [
  hit("note", "Landing page.md", 1, "Landing page"),
  hit("note", "projects/Website relaunch/Research/Competitors.md", 1, "Competitors"),
  hit("task", "projects/Website relaunch/index.md", 7, "Draft copy for Landing page"),
  hit("task", "Inbox.md", 3, "Plan the landing page launch"),
];
// `?agents`: Settings → Agents with the fake engine's two connections (R-3.6.78); with a value, the
// Connect dialog clicked through to that step for Claude Code: `review` (the command it runs),
// `sandbox` (Use in your sandbox, R-3.6.80), `waiting` (the live check, R-3.6.79), `probe` (the
// sandbox check waiting for its command, R-3.3.93), `probe-done` (its four lines, one failed) or
// `help` (Which sandboxes work?).
const agents = params.get("agents");
if (agents !== null) window.location.hash = "#/settings";
let platform = createFakePlatform("desktop");
// `?update`: the update offer (R-3.6.168) for 0.1.4 with its release notes, opened by the first
// automatic check, 10 seconds after the start.
if (params.has("update")) {
  const notes = (await import("../../../../docs/release-notes/0.1.4.md?raw")).default.trim();
  const page = "https://github.com/chaordic-io/allmend/releases/tag/v0.1.4";
  platform = {
    ...platform,
    updates: {
      check: () => Promise.resolve({ kind: "available", version: "0.1.4", current: "0.1.3", notes, date: null, inPlace: true, page }),
      download: () => Promise.resolve(),
      install: () => new Promise<void>(() => undefined),
    },
  };
}
if (agents === "probe-done") {
  platform.agents?.checkStatuses.push({
    state: "done",
    result: { sameVault: "pass", writesReachApp: "fail", locksShared: "pass", ownedByYou: "pass", mount: "9p" },
  });
}
createRoot(root).render(
  <StrictMode>
    <App core={core} platform={platform} keyboard="other" languages={languages} />
  </StrictMode>,
);
if (agents !== null && agents !== "") {
  const messages = await loadMessages(resolveLocale(languages));
  const text = (key: MessageKey) => messages[key];
  /** Clicks the first button (inside the dialog once it is open) whose text starts with `label`. */
  const click = async (label: string, inDialog = true) => {
    for (let tries = 0; tries < 200; tries += 1) {
      const scope = inDialog ? document.querySelector("[role=dialog]") : document;
      const button = [...(scope?.querySelectorAll("button") ?? [])].find((b) => b.textContent.startsWith(label));
      if (button !== undefined && !button.disabled) {
        button.click();
        return;
      }
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    throw new Error(`demo: no button ${label}`);
  };
  await click(text("agents.connect"), false);
  await click("Claude Code");
  if (agents === "sandbox" || agents === "probe" || agents === "probe-done" || agents === "help") {
    await click(text("connect.how.sandbox"));
    await click(text("connect.next"));
    if (agents === "help") await click(text("connect.help.open"));
    if (agents === "probe" || agents === "probe-done") await click(text("connect.checkConnection"));
  } else {
    await click(text("connect.how.connect"));
    await click(text("connect.review"));
    if (agents === "waiting") await click(text("connect.connect"));
  }
}
