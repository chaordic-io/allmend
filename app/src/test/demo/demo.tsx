// The screenshot page (test-only): the real app on the demo vault. Built by vite.demo.config.ts
// with the production content security policy, so screenshots also prove the UI runs under it.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../../App";
import "../../styles.css";
import { createDemoCore } from "../demoData";
import { createFakePlatform } from "../render";

const root = document.getElementById("root");
if (root === null) throw new Error("no #root");
const params = new URLSearchParams(window.location.search);
const languages = params.get("lang")?.split(",") ?? ["en-US"];
createRoot(root).render(
  <StrictMode>
    <App core={createDemoCore()} platform={createFakePlatform("desktop")} keyboard="other" languages={languages} />
  </StrictMode>,
);
