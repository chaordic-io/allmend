// SPDX-License-Identifier: AGPL-3.0-or-later
// Presence where the app shows it (R-3.6.178): under the shown note's title, who else has it open
// and whether it is edited live with them; Settings → Accounts, the switch that turns sharing
// one's own presence off. The live hub is a stand-in here; live.test.ts and liveSession.test.ts
// pin the connection and the session.
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { sharePresence, type LiveApi, type LiveNote, type LiveNoteHost, type LivePresence } from "../../core/live";
import type { NotePath } from "../../core/types";
import { createIntl } from "react-intl";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { createFakeAccounts } from "../../test/fakeAccounts";
import { createFakePlatform, renderApp } from "../../test/render";
import { namesOf } from "./LiveHere";

/** A live hub that says who has what open, and keeps the shown note's host. */
function fakeLive(open: LivePresence[]) {
  const listeners = new Set<() => void>();
  const hosts: LiveNoteHost[] = [];
  const api: LiveApi = {
    open: () => open,
    subscribe: (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    show: (_vault, _path, host): LiveNote => {
      hosts.push(host);
      return { participant: "me-participant-00001", send: () => undefined, release: () => undefined };
    },
  };
  return { api, hosts };
}

const ana: LivePresence = { participant: "ana-participant-0001", actor: "user:u2", name: "ana", note: PROJECT_PATH, since: 1, editor: true, me: false };
const sam: LivePresence = { ...ana, participant: "sam-participant-0001", actor: "user:u3", name: "sam", note: "Inbox.md" as NotePath };

/** The editor shows its note to the live hub, and its session with ana starts (this page the writer): the line under the title then says `line`. */
async function sessionWithAna(live: ReturnType<typeof fakeLive>, line: string): Promise<void> {
  await waitFor(() => {
    expect(live.hosts.length).toBeGreaterThan(0);
  });
  act(() => {
    live.hosts[live.hosts.length - 1]?.peers([{ ...ana, participant: "me-participant-00001", actor: "user:u1", name: "bo", since: 1, me: true }, { ...ana, since: 2 }]);
  });
  await waitFor(() => {
    expect(document.querySelector(".note__live")?.textContent).toBe(line);
  });
}

afterEach(() => {
  act(() => {
    sharePresence.write(true);
  });
});

describe("R-3.6.178: who else has the note open", () => {
  it("names the others with the shown note open, and only them", async () => {
    const live = fakeLive([ana, sam]);
    const platform = { ...createFakePlatform("web"), live: live.api };
    window.location.hash = `#/notes/${PROJECT_PATH}`;
    renderApp({ core: createDemoCore(), platform });
    expect(await screen.findByText("ana also has this note open")).toBeInTheDocument();
    expect(screen.queryByText(/sam also/)).toBeNull();
    // The notes tree marks the note sam has open (R-3.6.178).
    expect(screen.getByRole("treeitem", { name: "Inbox", description: "Open now: sam" })).toBeInTheDocument();
    // The editor shows its note to the live hub; the writer's session starts: the line says the
    // note is edited live.
    await sessionWithAna(live, "Editing live with ana");
  });

  it("shows nothing without live co-editing (the desktop app)", async () => {
    window.location.hash = `#/notes/${PROJECT_PATH}`;
    renderApp({ core: createDemoCore() });
    await screen.findAllByRole("heading", { level: 1 });
    expect(document.querySelector(".note__live")).toBeNull();
  });

  it("words those the member list doesn't name yet for their place in each sentence", async () => {
    const unnamed = (actor: string, note = PROJECT_PATH): LivePresence => ({ ...ana, participant: `${actor.slice(5)}-participant-00001`, actor, name: null, note });
    const live = fakeLive([unnamed("user:u4"), unnamed("user:u5", "Inbox.md" as NotePath), { ...sam, actor: "user:u6", participant: "u6-participant-000001" }]);
    const platform = { ...createFakePlatform("web"), live: live.api };
    window.location.hash = `#/notes/${PROJECT_PATH}`;
    renderApp({ core: createDemoCore(), platform });
    expect(await screen.findByText("Someone else also has this note open")).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "Inbox", description: "Open now: sam and someone else" })).toBeInTheDocument();
  });

  it("counts several unnamed people once each, after the named", () => {
    const intl = createIntl({ locale: "en-US", messages: en });
    const others = (count: number, c: string) => intl.formatMessage({ id: "live.others" }, { count, case: c });
    expect(intl.formatMessage({ id: "live.here" }, { names: intl.formatList(["ana", others(2, "subject")], { type: "conjunction" }), count: 3 })).toBe("ana and 2 others also have this note open");
    expect(intl.formatMessage({ id: "live.hereOthers" }, { count: 2 })).toBe("2 other people also have this note open");
  });

  it("declines them where the language does (German: with, by)", () => {
    const intl = createIntl({ locale: "de-DE", messages: de });
    const others = (count: number, c: string) => intl.formatMessage({ id: "live.others" }, { count, case: c });
    expect(intl.formatMessage({ id: "live.treeOpen" }, { names: others(1, "by") })).toBe("Gerade geöffnet von jemand anderem");
    expect(intl.formatMessage({ id: "live.joining" }, { names: intl.formatList(["ana", others(2, "with")], { type: "conjunction" }) })).toBe("Live-Bearbeitung mit ana und 2 weiteren Personen startet …");
    expect(intl.formatMessage({ id: "live.hereOthers" }, { count: 1 })).toBe("Jemand anderes hat diese Notiz auch geöffnet");
  });

  it("names who also has the note open without editing while a session runs (assumed 2026-12-22)", async () => {
    const cy: LivePresence = { ...ana, participant: "cy-participant-00001", actor: "user:u7", name: "cy", editor: false, since: 3 };
    const live = fakeLive([ana, cy]);
    const platform = { ...createFakePlatform("web"), live: live.api };
    window.location.hash = `#/notes/${PROJECT_PATH}`;
    renderApp({ core: createDemoCore(), platform });
    expect(await screen.findByText("ana and cy also have this note open")).toBeInTheDocument();
    await sessionWithAna(live, "Editing live with ana; cy also has it open");
  });

  it("names each person once, and someone the members don't name", () => {
    expect(namesOf([ana, { ...ana, participant: "ana-second-tab-0001" }, { ...sam, name: null }], "Someone")).toEqual(["ana", "Someone"]);
  });
});

describe("R-3.6.178: sharing one's presence", () => {
  it("is on by default and turned off in Settings", async () => {
    const platform = { ...createFakePlatform("web"), live: fakeLive([]).api, accounts: createFakeAccounts() };
    window.location.hash = "#/settings";
    renderApp({ core: createDemoCore(), platform });
    const box = await screen.findByRole("checkbox", { name: en["live.share"] });
    expect(box).toBeChecked();
    await userEvent.click(box);
    expect(sharePresence.read()).toBe(false);
  });
});
