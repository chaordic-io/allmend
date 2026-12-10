// SPDX-License-Identifier: AGPL-3.0-or-later
// The "/" menu's Input in a procedure note (R-3.6.99, R-3.10.53; docs/proposals/procedure-guidance.md
// §3.4): a small name field at the "/", as the table size picker opens there (R-3.6.66). Enter or
// Add asks the core to put `{{name}}` at the cursor and the name in `inputs:`; a name an input
// can't be is marked on the field with why (the core's reason), and the field stays open.
// Escape closes it and gives the focus back to the note.
import { useId, useState, type SyntheticEvent } from "react";
import type { InputNameProblem } from "../../core/errors";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { AnchoredPopover, type Anchor } from "../ui/AnchoredPopover";

/** Why a name is refused, in the app's words, per the core's reason (R-3.10.53). */
export const INPUT_NAME_MESSAGE = {
  empty: "slash.inputEmpty",
  character: "slash.inputCharacter",
  variable: "slash.inputVariable",
  inputs: "slash.inputInputs",
  unwritable: "slash.inputUnwritable",
} as const satisfies Record<InputNameProblem, MessageKey>;

/**
 * The name field. `onAdd(name)` asks for the edit and settles with the core's reason when the
 * name is refused (the field stays open, marked), or null once it is in (the editor closes the
 * field). `onClose(refocus)` closes it (Escape, or a press outside it).
 */
export function ProcedureInputField({
  anchor,
  onAdd,
  onClose,
}: {
  readonly anchor: Anchor;
  readonly onAdd: (name: string) => Promise<InputNameProblem | null>;
  readonly onClose: (refocus: boolean) => void;
}) {
  const t = useT();
  const fieldId = useId();
  const errorId = useId();
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<InputNameProblem | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    void onAdd(name).then((reason) => {
      setBusy(false);
      setProblem(reason);
    });
  };
  return (
    <AnchoredPopover anchor={anchor} label={t("procedure.helpInput")} className="procedure-input" width={280} height={160} onClose={onClose}>
      <form className="procedure-input__form" onSubmit={submit}>
        <label htmlFor={fieldId}>{t("slash.inputLabel")}</label>
        <input
          id={fieldId}
          type="text"
          autoComplete="off"
          spellCheck={false}
          value={name}
          data-autofocus
          aria-invalid={problem !== null}
          {...(problem === null ? {} : { "aria-describedby": errorId })}
          onChange={(event) => {
            setName(event.currentTarget.value);
            setProblem(null);
          }}
        />
        <button type="submit" className="button button--primary" disabled={busy}>
          {t("slash.inputAdd")}
        </button>
        {problem !== null && (
          <p id={errorId} className="section__status section__status--error" role="alert">
            {t(INPUT_NAME_MESSAGE[problem])}
          </p>
        )}
      </form>
    </AnchoredPopover>
  );
}
