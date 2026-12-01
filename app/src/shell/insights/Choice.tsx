// A labelled choice of one value on the Insights page (a period, a project, who, how long untouched).
import { useId } from "react";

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
