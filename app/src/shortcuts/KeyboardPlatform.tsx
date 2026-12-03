// SPDX-License-Identifier: AGPL-3.0-or-later
// The keyboard platform the app was given (main.tsx works it out once; tests choose one): the one
// source every shortcut reads its modifiers from, so the capture field's keys and the editor's
// follow the same platform as the shell's.
import { createContext, useContext } from "react";
import { detectPlatform, type Platform } from "./keymap";

export const KeyboardPlatform = createContext<Platform | null>(null);

/** The app's keyboard platform; outside the shell (a component rendered alone), the browser's. */
export function useKeyboardPlatform(): Platform {
  return useContext(KeyboardPlatform) ?? detectPlatform(navigator);
}
