// SPDX-License-Identifier: AGPL-3.0-or-later
// Filling in and sending the Sign in to a server dialog (app/src/shell/settings/Accounts.tsx
// SignInDialog), for the tests that sign in through it.
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import en from "../i18n/locales/en-US.json";

/**
 * Waits for the sign-in dialog, types the address when `server` is given (the web app asks for
 * none), the email and the password, and presses `submit` (Sign in by default). The dialog.
 */
export async function signInThrough(
  { server, email = "me@example.com", password = "correct horse", submit = en["accounts.signIn"] }: { readonly server?: string; readonly email?: string; readonly password?: string; readonly submit?: string } = {},
): Promise<HTMLElement> {
  const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
  if (server !== undefined) await userEvent.type(within(dialog).getByLabelText(en["accounts.server"]), server);
  await userEvent.type(within(dialog).getByLabelText(en["accounts.email"]), email);
  await userEvent.type(within(dialog).getByLabelText(en["accounts.password"]), password);
  await userEvent.click(within(dialog).getByRole("button", { name: submit }));
  return dialog;
}
