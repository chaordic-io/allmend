// SPDX-License-Identifier: AGPL-3.0-or-later
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { createRuntime } from "./runtime";
import { detectPlatform } from "./shortcuts/keymap";
import "./styles.css";

const root = document.getElementById("root");
if (root === null) throw new Error("index.html has no #root");
void createRuntime().then(({ core, platform }) => {
  createRoot(root).render(
    <StrictMode>
      <App core={core} platform={platform} keyboard={detectPlatform(navigator)} />
    </StrictMode>,
  );
});
