import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { describe, expect, it, vi } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { NotePath, VaultId, VaultScope } from "../../core/types";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import fi from "../../i18n/locales/fi.json";
import fr from "../../i18n/locales/fr-FR.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createDemoCore, withHandoff } from "../../test/demoData";
import { VAULT } from "../../test/fakeCore";
import { appStateOf, createFakePlatform, present } from "../../test/render";
import { AppStateProvider, type AppState } from "../AppState";
import { ToastProvider } from "../Toast";
import { CHANGES_PAGE, ChangesView } from "./ChangesView";

describe("R-3.6.23: Show older changes", () => {
  it("starts again at the first page in another scope", async () => {
    const core = createDemoCore();
    const base = present(core.data.history[0]);
    core.data.history = Array.from({ length: 3 * CHANGES_PAGE }, (_, i) => ({ ...base, id: `c-${String(i)}`, at: new Date(Date.parse("2026-11-27T12:00:00Z") - i * 60_000).toISOString() }));
    const history = vi.spyOn(core, "history");
    const state = (scope: VaultScope): AppState => appStateOf(VAULT, scope);
    const wrap = (scope: VaultScope, children: ReactNode) => (
      <IntlProvider locale="en-US" messages={en}>
        <CoreProvider core={core}>
          <PlatformProvider platform={createFakePlatform()}>
            <ToastProvider>
              <AppStateProvider value={state(scope)}>{children}</AppStateProvider>
            </ToastProvider>
          </PlatformProvider>
        </CoreProvider>
      </IntlProvider>
    );
    const all: VaultScope = { kind: "all" };
    const view = render(wrap(all, <ChangesView />));
    /** Waits until the feed shows `pages` pages of changes. */
    const shows = (pages: number) =>
      waitFor(() => {
        expect(document.querySelectorAll("li.change")).toHaveLength(pages * CHANGES_PAGE);
      });
    await shows(1);
    await userEvent.click(screen.getByRole("button", { name: en["changes.showOlder"] }));
    await shows(2);
    view.rerender(wrap({ kind: "vault", vault: "v-personal" as VaultId }, <ChangesView />));
    await shows(1);
    expect(history.mock.calls.at(-1)?.[1]).toMatchObject({ limit: CHANGES_PAGE + 1 });
  });
});

describe("R-3.6.72: an outside write over a recent change", () => {
  const wrap = (core: ReturnType<typeof createDemoCore>, locale = "en-US", messages: Record<string, string> = en) => (
    <IntlProvider locale={locale} messages={messages}>
      <CoreProvider core={core}>
        <PlatformProvider platform={createFakePlatform()}>
          <ToastProvider>
            <AppStateProvider value={appStateOf(VAULT, { kind: "all" })}>
              <ChangesView />
            </AppStateProvider>
          </ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );

  /** The demo's overwrite, over changes by sam and by this app. */
  const twoAuthors = () => {
    const core = createDemoCore();
    withHandoff(core);
    const at = new Date().toISOString();
    core.data.history = core.data.history.map((e) =>
      e.overwrote === null ? e : { ...e, overwrote: { changes: [{ id: "c-a", actor: "user:sam", at }, { id: "c-b", actor: "app", at }], restored: false } },
    );
    return core;
  };

  it("is flagged with who replaced whose change and when, and Restore merges it back", async () => {
    const core = createDemoCore();
    withHandoff(core);
    const flagged = present(core.data.history.find((e) => e.overwrote !== null));
    const time = new Intl.DateTimeFormat("en-US", { timeStyle: "short" }).format(new Date(present(flagged.overwrote?.changes[0]).at));
    // Authors sit mid-sentence, so `changes.overwrote.author` words them in lower case ("by this app").
    const text = `Claude (agent)’s write replaced a change by this app from ${time}.`;
    const view = render(wrap(core));
    expect(await screen.findByText(text)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: `Restore: ${text}` }));
    expect(await screen.findByText(en["changes.restoredToast"])).toBeInTheDocument();
    expect(core.restored).toEqual([flagged.id]);
    // The fake marks it restored, as the core does once the text is back.
    view.rerender(wrap(core));
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: `Restore: ${text}` })).toBeNull();
    });
  });

  it("says the note shows both when the merge kept both versions in a conflict callout", async () => {
    const core = createDemoCore();
    withHandoff(core);
    const restore = core.restore.bind(core);
    vi.spyOn(core, "restore").mockImplementation(async (vault, change) => ({
      ...(await restore(vault, change)),
      merges: [{ path: "Plan.md" as NotePath, conflicts: [{ kind: "text", line: 3, local: "B", remote: "C" }] }],
    }));
    render(wrap(core));
    await userEvent.click(await screen.findByRole("button", { name: /^Restore: / }));
    expect(await screen.findByText(en["changes.restoredBoth"])).toBeInTheDocument();
    expect(screen.queryByText(en["changes.restoredToast"])).toBeNull();
  });

  it("reports a failed restore and keeps Restore offered", async () => {
    const core = createDemoCore();
    withHandoff(core);
    core.failNext("restore", new CoreError("conflict", "the note kept changing while it was restored; try again"));
    render(wrap(core));
    const button = await screen.findByRole("button", { name: /^Restore: / });
    await userEvent.click(button);
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
    expect(core.restored).toEqual([]);
    expect(screen.queryByText(en["changes.restoredToast"])).toBeNull();
    expect(screen.getByRole("button", { name: /^Restore: / })).toBeInTheDocument();
  });

  it.each([
    ["de-DE", de, "Eine andere App hat beim Speichern eine Änderung von dieser App überschrieben"],
    ["fr-FR", fr, "En enregistrant, une autre app a écrasé une modification apportée par cette app à"],
    ["fi", fi, "Toinen sovellus korvasi tallentaessaan tämän sovelluksen klo"],
  ])("%s words the actors for their place in the sentence", async (locale, messages, sentence) => {
    const core = createDemoCore();
    withHandoff(core);
    core.data.history = core.data.history.map((e) => (e.overwrote === null ? e : { ...e, actor: "external" }));
    render(wrap(core, locale, messages));
    expect(await screen.findByText((text) => text.startsWith(sentence))).toBeInTheDocument();
  });

  it("fi: several authors in the genitive, the count after the participle so it counts the changes", async () => {
    const core = twoAuthors();
    render(wrap(core, "fi", fi));
    expect(await screen.findByText(/^Claude \(agentti\) korvasi tallentaessaan käyttäjän sam ja tämän sovelluksen klo .+ alkaen tekemät 2 muutosta\.$/)).toBeInTheDocument();
  });

  it("shows Restored, and no Restore, once the text is back", async () => {
    const core = createDemoCore();
    withHandoff(core);
    core.data.history = core.data.history.map((e) => (e.overwrote === null ? e : { ...e, overwrote: { ...e.overwrote, restored: true } }));
    render(wrap(core));
    expect(await screen.findByText(en["changes.restored"])).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Restore: / })).toBeNull();
  });

  it("names several authors and counts their changes", async () => {
    const core = twoAuthors();
    render(wrap(core));
    // `changes.overwrote.author` words authors for their mid-sentence place: "this app", not "This app".
    expect(await screen.findByText(/Claude \(agent\)’s write replaced 2 changes by sam and this app from/)).toBeInTheDocument();
  });
});
