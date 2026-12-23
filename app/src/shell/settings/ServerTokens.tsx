// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Agents, "Server tokens" (docs/proposals/app-sync.md §3.13a, §Q11 (a), §3.17, §Q22 (b);
// R-3.6.78): the account's agent tokens on each server this computer is signed in to, each to
// revoke; the ones this computer sends a local agent's changes with marked (R-3.4.36), and a refused
// one's use to stop. Desktop only: the web build has no local agents and no shell to ask.
import { useCallback, useEffect, useId, useMemo, useState } from "react";
import { useIntl } from "react-intl";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { toAccountsFailure, type AccountsApi, type AccountsFailure, type AgentTokenView } from "../../platform/accounts";
import { usePlatform } from "../../platform/PlatformProvider";
import { formatInstant, GLYPHS } from "../format";
import { accountsErrorKey } from "./accountErrors";
import { useAccountsRevision } from "./accountsRevision";

/** `agent:`, as every agent's name is written (R-3.6.75); never translated. */
const AGENT = "agent:";

/** What a server's part shows: its tokens, or why they could not be read. */
type Listed = { readonly tokens: readonly AgentTokenView[] } | { readonly failure: AccountsFailure };

/** The agent tokens the platform can list and revoke (the desktop app). */
type TokenApi = Required<Pick<AccountsApi, "agentTokens" | "revokeAgentToken" | "forgetAgentToken">> & Pick<AccountsApi, "list">;

function TokenRow({ token, busy, onRevoke, onStop }: { readonly token: AgentTokenView; readonly busy: boolean; readonly onRevoke: () => void; readonly onStop: () => void }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const titleId = useId();
  const name = AGENT + token.name;
  return (
    <li className="list__row agent-row" aria-labelledby={titleId}>
      <div className="agent-row__about">
        <span id={titleId} className="list__title">
          <code className="agent-row__name">{name}</code>
        </span>
        <span className="list__detail">
          {token.role === "viewer" ? t("agents.access.read") : t("agents.access.edit")}
          {GLYPHS.separator}
          {t("agents.tokens.vaults", { count: token.vaultIds.length })}
          {token.createdAt !== null && (
            <>
              {GLYPHS.separator}
              {token.lastUsedAt === null ? t("agents.tokens.neverUsed") : t("agents.tokens.lastUsed", { time: formatInstant(intl, token.lastUsedAt, dateFormat) })}
            </>
          )}
        </span>
        {token.keptHere && !token.refused && <span className="list__detail">{t("agents.tokens.keptHere")}</span>}
        {token.refused && <span className="list__detail agent-row__state">{t("agents.tokens.refused")}</span>}
      </div>
      <div className="agent-row__actions">
        {/* Only a token the server still has can be revoked; one only this computer lists has its use stopped. */}
        {token.createdAt !== null && (
          <button type="button" className="button" disabled={busy} aria-label={t("agents.tokens.revokeLabel", { name })} onClick={onRevoke}>
            {t("agents.tokens.revoke")}
          </button>
        )}
        {token.keptHere && (
          <button type="button" className="button" disabled={busy} aria-label={t("agents.tokens.stopLabel", { name })} onClick={onStop}>
            {t("agents.tokens.stop")}
          </button>
        )}
      </div>
    </li>
  );
}

function TokensOf({ api, refresh }: { readonly api: TokenApi; readonly refresh: number }) {
  const t = useT();
  const headingId = useId();
  const [servers, setServers] = useState<ReadonlyMap<string, Listed> | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  /** A token whose use was stopped here while its server could not be told: it stays valid there. */
  const [untold, setUntold] = useState<{ readonly server: string; readonly name: string } | null>(null);
  // A sign-in or sign-out in Settings → Accounts changes which servers are listed here.
  const accounts = useAccountsRevision();

  const load = useCallback(async () => {
    const signedIn = (await api.list()).filter((account) => account.signedIn).map((account) => account.server);
    const listed = await Promise.all(
      signedIn.map(async (server): Promise<[string, Listed]> => {
        try {
          return [server, { tokens: await api.agentTokens(server) }];
        } catch (raw: unknown) {
          return [server, { failure: toAccountsFailure(raw) }];
        }
      }),
    );
    return new Map(listed);
  }, [api]);

  useEffect(() => {
    let current = true;
    load().then(
      (loaded) => {
        if (current) setServers(loaded);
      },
      (raw: unknown) => {
        if (current) setFailure(toAccountsFailure(raw));
      },
    );
    return () => {
      current = false;
    };
  }, [load, refresh, accounts]);

  const act = (work: () => Promise<unknown>) => {
    setBusy(true);
    setFailure(null);
    setUntold(null);
    work()
      .then(load)
      .then(setServers, (raw: unknown) => {
        setFailure(toAccountsFailure(raw));
      })
      .finally(() => {
        setBusy(false);
      });
  };

  // Nothing to show until this computer is signed in to a server.
  if (servers === null || servers.size === 0) return failure === null ? null : <p role="alert" className="section__status section__status--error">{t(accountsErrorKey(failure))}</p>;
  return (
    <div className="agent-tokens" aria-labelledby={headingId} role="group">
      <h3 id={headingId}>{t("agents.tokens.title")}</h3>
      <p className="list__detail">{t("agents.tokens.intro")}</p>
      {[...servers].map(([server, listed]) => (
        <div key={server} className="agent-tokens__server">
          <h4 className="agent-tokens__heading">{server}</h4>
          {"failure" in listed ? (
            <p role="alert" className="section__status section__status--error">
              {t(accountsErrorKey(listed.failure))}
            </p>
          ) : listed.tokens.length === 0 ? (
            <p className="detail__empty">{t("agents.tokens.none")}</p>
          ) : (
            <ul className="list">
              {listed.tokens.map((token) => (
                <TokenRow
                  key={token.id}
                  token={token}
                  busy={busy}
                  onRevoke={() => {
                    act(() => api.revokeAgentToken(server, token.id));
                  }}
                  onStop={() => {
                    act(async () => {
                      // Forgotten here either way; a server that wasn't told still takes it (R-3.4.36).
                      const told = await api.forgetAgentToken(server, token.name);
                      if (!told) setUntold({ server, name: AGENT + token.name });
                    });
                  }}
                />
              ))}
            </ul>
          )}
        </div>
      ))}
      {untold !== null && (
        <p role="status" className="section__status">
          {t("agents.tokens.stoppedUntold", untold)}
        </p>
      )}
      {failure !== null && (
        <p role="alert" className="section__status section__status--error">
          {t(accountsErrorKey(failure))}
        </p>
      )}
    </div>
  );
}

/** The token calls of `accounts`, when it has them all (the desktop app). */
function tokenApi(accounts: AccountsApi | undefined): TokenApi | null {
  if (accounts === undefined) return null;
  const agentTokens = accounts.agentTokens?.bind(accounts);
  const revokeAgentToken = accounts.revokeAgentToken?.bind(accounts);
  const forgetAgentToken = accounts.forgetAgentToken?.bind(accounts);
  if (agentTokens === undefined || revokeAgentToken === undefined || forgetAgentToken === undefined) return null;
  return { list: () => accounts.list(), agentTokens, revokeAgentToken, forgetAgentToken };
}

/** Settings → Agents' server tokens, where the platform has them (the desktop app); read again whenever `refresh` changes (a Connect that may have issued one closed). */
export function ServerTokens({ refresh = 0 }: { readonly refresh?: number }) {
  const { accounts } = usePlatform();
  const api = useMemo(() => tokenApi(accounts), [accounts]);
  return api === null ? null : <TokensOf api={api} refresh={refresh} />;
}
