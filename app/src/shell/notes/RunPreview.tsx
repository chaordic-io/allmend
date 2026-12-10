// SPDX-License-Identifier: AGPL-3.0-or-later
// The run preview in "Start procedure" (R-3.6.118; docs/proposals/procedure-guidance.md §3.5):
// what the run would hold, from the core's `previewRun` (R-3.10.54), which runs the start without
// writing. It follows the fields after a short pause; an answer to values typed since is dropped.
// It is a labelled region with no live announcement, so a screen reader is not read the whole
// preview on each keystroke; a refused value is marked on its field, as Start marks it.
import { useEffect, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { PreviewSection, PreviewStep, RunPreview, RunPreviewRequest, VaultId } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { formatDateValue, GLYPHS } from "../format";

/** How long the preview waits after the last change before asking the core (§3.5, a convention). */
export const PREVIEW_PAUSE_MS = 150;

/** The preview's state: the last answer, or the failure of the last request; both null before the first. */
export interface PreviewState {
  readonly preview: RunPreview | null;
  readonly error: CoreError | null;
}

/**
 * The core's preview of `request`, asked `PREVIEW_PAUSE_MS` after it last changed. Only the answer
 * to the newest request is taken: one that comes back after a newer request was made, early or
 * late, is dropped, so a stale preview never replaces a newer one.
 */
export function useRunPreview(vault: VaultId, request: RunPreviewRequest): PreviewState {
  const core = useCore();
  const [state, setState] = useState<PreviewState>({ preview: null, error: null });
  const newest = useRef(0);
  const key = JSON.stringify(request);
  useEffect(() => {
    newest.current += 1;
    const asked = newest.current;
    const wanted = JSON.parse(key) as RunPreviewRequest;
    const timer = window.setTimeout(() => {
      core.previewRun(vault, wanted).then(
        (preview) => {
          if (asked === newest.current) setState({ preview, error: null });
        },
        (raw: unknown) => {
          if (asked === newest.current) setState({ preview: null, error: toCoreError(raw) });
        },
      );
    }, PREVIEW_PAUSE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [core, vault, key]);
  return state;
}

/** A tree node: a step and the steps under it. */
interface Nested {
  readonly step: PreviewStep;
  readonly children: Nested[];
}

/**
 * The flat steps (each with its depth) as a tree: each step under the last step before it that is
 * less deep, at the top when there is none, so no step is dropped or moved whatever the depths.
 */
export function nestSteps(steps: readonly PreviewStep[]): Nested[] {
  const top: Nested[] = [];
  // The steps that can still take children, their depths rising.
  const open: Nested[] = [];
  for (const step of steps) {
    const node: Nested = { step, children: [] };
    while ((open.at(-1)?.step.depth ?? -1) >= step.depth) open.pop();
    const parent = open.at(-1);
    (parent === undefined ? top : parent.children).push(node);
    open.push(node);
  }
  return top;
}

/** A step's dates, as its chips name them, in the user's date format. */
function StepDates({ step }: { readonly step: PreviewStep }) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const show = (value: string) => formatDateValue(intl, value, preference);
  const parts = [
    step.start === null ? null : t("chip.start", { date: show(step.start) }),
    step.due === null ? null : t("chip.due", { date: show(step.due) }),
    step.remind === null ? null : t("chip.remind", { date: show(step.remind) }),
  ].filter((p) => p !== null);
  if (parts.length === 0) return null;
  return <span className="run-preview__dates">{parts.join(GLYPHS.separator)}</span>;
}

/** "Then: <section>", a closed disclosure over the section's steps; a section already open above it is named only. */
function Then({ section, sections, trail }: { readonly section: PreviewSection; readonly sections: readonly PreviewSection[]; readonly trail: readonly string[] }) {
  const t = useT();
  const id = useId();
  const [open, setOpen] = useState(false);
  const label = t("procedure.previewThen", { section: section.name });
  if (trail.includes(section.name)) return <span className="run-preview__then">{label}</span>;
  return (
    <>
      <button
        type="button"
        className="run-preview__then link-button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => {
          setOpen((o) => !o);
        }}
      >
        {label}
      </button>
      <div id={id} hidden={!open}>
        {open && <Steps nodes={nestSteps(section.steps)} sections={sections} trail={[...trail, section.name]} />}
      </div>
    </>
  );
}

/** The steps as nested lists: a decision marked as one, its options under it, each with its branch. */
function Steps({ nodes, sections, trail }: { readonly nodes: readonly Nested[]; readonly sections: readonly PreviewSection[]; readonly trail: readonly string[] }) {
  const t = useT();
  return (
    <ul className="run-preview__steps">
      {nodes.map(({ step, children }, i) => (
        <li key={i} className="run-preview__step">
          {step.decision && <span className="run-preview__mark">{t("procedure.helpDecision")}</span>}
          <span className="run-preview__title">{step.title}</span>
          <StepDates step={step} />
          {step.options.length > 0 && (
            <ul className="run-preview__options">
              {step.options.map((option, n) => {
                const section = option.section === null ? undefined : sections.find((s) => s.name === option.section);
                return (
                  <li key={n} className="run-preview__option">
                    <span>{option.label}</span>
                    {section !== undefined && <Then section={section} sections={sections} trail={trail} />}
                  </li>
                );
              })}
            </ul>
          )}
          {children.length > 0 && <Steps nodes={children} sections={sections} trail={trail} />}
        </li>
      ))}
    </ul>
  );
}

/**
 * The "Preview" region below the fields (R-3.6.118): the run's title, where it goes, and its steps
 * as they would be written. `place` names the target. A refusal shows here as a short note (the
 * field itself is marked by the dialog); another failure says the preview isn't available.
 */
export function RunPreviewRegion({ state, place }: { readonly state: PreviewState; readonly place: string }) {
  const t = useT();
  const headingId = useId();
  const { preview, error } = state;
  return (
    <section className="run-preview" aria-labelledby={headingId}>
      <h3 id={headingId} className="run-preview__heading">
        {t("procedure.previewTitle")}
      </h3>
      {error !== null ? (
        <p className="run-preview__note">{error.refusal?.kind === "invalidInput" ? t("procedure.previewRefused") : t("procedure.previewFailed")}</p>
      ) : (
        preview !== null && (
          <>
            <p className="run-preview__run">{preview.title}</p>
            <p className="run-preview__place">{t("procedure.previewGoesTo", { place })}</p>
            {preview.steps.length === 0 ? (
              <p className="run-preview__note">{t("procedure.previewNoSteps")}</p>
            ) : (
              <Steps nodes={nestSteps(preview.steps)} sections={preview.sections} trail={[]} />
            )}
          </>
        )
      )}
    </section>
  );
}
