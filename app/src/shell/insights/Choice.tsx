// SPDX-License-Identifier: AGPL-3.0-or-later
// A labelled choice of one value on the Insights page (a period, a project, who, how long untouched).
import { useId, useState, type ReactNode, type SyntheticEvent } from "react";
import { useCore } from "../../core/CoreProvider";
import type { VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { useLoad } from "../useLoad";

/** A labelled choice of one value (a period, a project, who); the label names the field by its `for`. */
export function Choice({ label, value, options, onChange }: { readonly label: string; readonly value: string; readonly options: readonly { readonly value: string; readonly label: string }[]; readonly onChange: (value: string) => void }) {
  const id = useId();
  return (
    <div className="insights__field">
      <label htmlFor={id}>{label}</label>
      <select
        id={id}
        value={value}
        onChange={(event) => {
          onChange(event.currentTarget.value);
        }}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </div>
  );
}

/**
 * A "Project" choice over the vault's projects (R-3.6.129, R-3.6.133): the chosen key ("" for
 * all) and the field. A chosen project that is gone (its folder deleted, here or by sync) is all
 * projects again, as the field then shows, so its stats never stay on "not found".
 */
export function useProjectChoice(vault: VaultId): readonly [string, ReactNode] {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const [chosen, setProject] = useState("");
  const projects = useLoad(() => core.listProjects({ kind: "vault", vault }), [core, vault, revision]);
  const options = projects.status === "ready" ? projects.value.filter((p) => p.vault === vault) : [];
  const project = projects.status === "ready" && !options.some((p) => p.key === chosen) ? "" : chosen;
  const field = <Choice label={t("stats.project")} value={project} options={[{ value: "", label: t("stats.allProjects") }, ...options.map((p) => ({ value: p.key, label: p.title }))]} onChange={setProject} />;
  return [project, field];
}

/** A tag filter (R-3.6.127, R-3.6.133): typed, applied on submit, a leading `#` dropped. */
export function TagField({ onTag }: { readonly onTag: (tag: string) => void }) {
  const t = useT();
  const [typed, setTyped] = useState("");
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    onTag(typed.trim().replace(/^#/u, ""));
  };
  return (
    <form className="insights__field" role="search" onSubmit={submit}>
      <label>
        <span>{t("graph.tag")}</span>
        <input
          type="search"
          value={typed}
          placeholder={t("graph.tagPlaceholder")}
          onChange={(event) => {
            setTyped(event.currentTarget.value);
          }}
        />
      </label>
      <button type="submit" className="button button--small">
        {t("graph.apply")}
      </button>
    </form>
  );
}
