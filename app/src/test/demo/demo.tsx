// The screenshot page (test-only): the real app on the demo vault. Built by vite.demo.config.ts
// with the production content security policy, so screenshots also prove the UI runs under it.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../../App";
import "../../styles.css";
import { loadCoreWasm } from "../coreParse";
import type { NotePath } from "../../core/types";
import { createDemoCore, withClosed, withHandoff } from "../demoData";
import { VAULT } from "../fakeCore";
import { createFakePlatform } from "../render";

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
// `?closed`: a paused, a done and an archived project beside the demo's two (R-3.6.60).
if (params.has("closed")) withClosed(core, { kitchen: "Kitchen", trip: "Trip to Rome", birthday: "Plan a birthday" });
// The one field's mixed rows for "lan" (R-3.6.54): notes, then open tasks, then the commands.
const hit = (kind: "note" | "task", path: string, line: number, title: string) => ({ kind, vault: VAULT.id, path: path as NotePath, line, title, snippet: title, highlights: [], score: 1, task: null });
core.data.ranked["lan"] = [
  hit("note", "Landing page.md", 1, "Landing page"),
  hit("note", "projects/Website relaunch/Research/Competitors.md", 1, "Competitors"),
  hit("task", "projects/Website relaunch/index.md", 7, "Draft copy for Landing page"),
  hit("task", "Inbox.md", 3, "Plan the landing page launch"),
];
createRoot(root).render(
  <StrictMode>
    <App core={core} platform={createFakePlatform("desktop")} keyboard="other" languages={languages} />
  </StrictMode>,
);
