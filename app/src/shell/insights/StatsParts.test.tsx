// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.10.45, app-sync §3.7: Insights' actors in a vault on a sync server. A person's `user:<id>`
// is named by their member handle, then by the people list's display name for that handle; a
// device keeps its "(device)" wording, even when its name is a member's handle.
import { render, screen, waitFor } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import en from "../../i18n/locales/en-US.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createFakeAccounts } from "../../test/fakeAccounts";
import { createFakeCore, VAULT } from "../../test/fakeCore";
import { createFakePlatform } from "../../test/render";
import { SyncPeopleProvider } from "../syncPeople";
import { useActorName } from "./StatsParts";

const ACTORS = ["user:u-ana", "device:d-1", "user:u-kim"];

function Names() {
  const nameOf = useActorName(VAULT.id, 1);
  return (
    <ul>
      {ACTORS.map((a) => (
        <li key={a}>{nameOf(a)}</li>
      ))}
    </ul>
  );
}

describe("R-3.10.45: Insights names actors as the vault's server does", () => {
  it("a person by the display name of their handle, a device as a device", async () => {
    const core = createFakeCore();
    core.data.collaborators = [
      { vault: VAULT.id, handle: "ana", name: "Ana Lind" },
      { vault: VAULT.id, handle: "bo", name: "Bo Jensen" },
    ];
    const accounts = createFakeAccounts();
    // The device is named like the member `bo`: still a device, never Bo Jensen.
    accounts.peopleData.set(VAULT.id, {
      me: "ana",
      names: { "user:u-ana": "ana", "device:d-1": "bo" },
    });
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    render(
      <IntlProvider locale="en-US" messages={en}>
        <PlatformProvider platform={platform}>
          <CoreProvider core={core}>
            <SyncPeopleProvider vaults={[VAULT.id]}>
              <Names />
            </SyncPeopleProvider>
          </CoreProvider>
        </PlatformProvider>
      </IntlProvider>,
    );
    expect(await screen.findByText("Ana Lind")).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByText(en["actor.device"].replace("{name}", "bo"))).toBeInTheDocument();
    });
    expect(screen.queryByText("Bo Jensen")).toBeNull();
    // Not named by the server: as recorded.
    expect(screen.getByText("u-kim")).toBeInTheDocument();
  });
});
