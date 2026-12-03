// SPDX-License-Identifier: AGPL-3.0-or-later
// An agent's display name and colour (R-3.6.82, R-3.3.88): written to `config.toml`'s
// `[agents.<name>]` in each vault the card covers, as the app, so every device shows the same.
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import { AGENT_COLORS, type AgentColor } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { useReportError } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { useToast } from "../Toast";
import { AgentMark } from "./AgentMark";
import type { AgentCard } from "./agents";

const COLOR_LABELS: Readonly<Record<AgentColor, MessageKey>> = {
  red: "agentColor.red",
  orange: "agentColor.orange",
  amber: "agentColor.amber",
  lime: "agentColor.lime",
  green: "agentColor.green",
  teal: "agentColor.teal",
  cyan: "agentColor.cyan",
  blue: "agentColor.blue",
  indigo: "agentColor.indigo",
  violet: "agentColor.violet",
  purple: "agentColor.purple",
  pink: "agentColor.pink",
};

/** Each colour's name in the UI's language. */
export function colorLabel(t: ReturnType<typeof useT>, color: AgentColor): string {
  return t(COLOR_LABELS[color]);
}

export function AgentIdentityDialog({ card, onClose }: { readonly card: AgentCard; readonly onClose: () => void }) {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const fail = useReportError();
  const { bump } = useAppState();
  const titleId = useId();
  const labelId = useId();
  const hintId = useId();
  const errorId = useId();
  const colorSet = card.entries.some((e) => e.color_set);
  const [label, setLabel] = useState(card.label ?? "");
  const [color, setColor] = useState<AgentColor | "auto">(colorSet ? card.color : "auto");
  const [invalid, setInvalid] = useState(false);
  const [saving, setSaving] = useState(false);
  // The colour the core generates is the card's when none is set; a set one hides it, so
  // "Automatic" shows the mark without a colour of its own (the accent).
  const generated = colorSet ? null : card.color;
  const save = async () => {
    setSaving(true);
    const trimmed = label.trim();
    const change = { label: trimmed === "" ? null : trimmed, color: color === "auto" ? null : color };
    // Every vault the card spans gets both (R-3.6.82), each under its own spelling of the name so
    // the core changes the table it already has instead of adding one in the card's case; one
    // written before another fails is shown with its new name and colour at once.
    let written = 0;
    try {
      for (const entry of card.entries) {
        await core.setAgent(entry.vault, entry.name, change);
        written += 1;
      }
      bump();
      toast({ text: t("agentsPage.saved") });
      onClose();
    } catch (raw: unknown) {
      if (written > 0) bump();
      setSaving(false);
      if (toCoreError(raw).code === "invalid") setInvalid(true);
      else fail(raw);
    }
  };
  return (
    <Dialog labelledBy={titleId} onClose={onClose} initialFocus="input[type=text]">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {t("agentsPage.identityOf", { name: card.label ?? card.name })}
        </h2>
        <div className="agent-field">
          <label htmlFor={labelId}>{t("agentsPage.label")}</label>
          <input
            id={labelId}
            type="text"
            value={label}
            maxLength={64}
            placeholder={card.name}
            aria-describedby={invalid ? `${hintId} ${errorId}` : hintId}
            aria-invalid={invalid}
            onChange={(event) => {
              setLabel(event.target.value);
              setInvalid(false);
            }}
          />
          <p id={hintId} className="agent-field__hint">
            {t("agentsPage.labelHint", { name: card.name })}
          </p>
          {invalid && (
            <p id={errorId} className="agent-field__error" role="alert">
              {t("agentsPage.labelInvalid")}
            </p>
          )}
        </div>
        <fieldset className="agent-colors">
          <legend>{t("agentsPage.color")}</legend>
          <label>
            <input
              type="radio"
              name={`${titleId}-color`}
              checked={color === "auto"}
              onChange={() => {
                setColor("auto");
              }}
            />
            <AgentMark name={card.name} color={generated} decorative />
            <span>{t("agentsPage.colorAuto")}</span>
          </label>
          {AGENT_COLORS.map((option) => (
            <label key={option}>
              <input
                type="radio"
                name={`${titleId}-color`}
                checked={color === option}
                onChange={() => {
                  setColor(option);
                }}
              />
              <AgentMark name={card.name} color={option} decorative />
              <span>{colorLabel(t, option)}</span>
            </label>
          ))}
        </fieldset>
        <div className="dialog__actions">
          <button type="button" className="button" onClick={onClose}>
            {t("agentsPage.cancel")}
          </button>
          <button type="submit" className="button button--primary" disabled={saving}>
            {t("agentsPage.save")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
