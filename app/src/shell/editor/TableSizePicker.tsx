// SPDX-License-Identifier: AGPL-3.0-or-later
// "Insert table"'s size picker (R-3.6.66; docs/proposals/visual-tables.md §3.4): a popover at the
// toolbar's button or the "/" with an 8 × 8 grid to sweep over, its size shown as it grows
// ("3 × 4", columns × rows, rows counting the header), and two number fields for any size up to 20
// columns and 100 rows (§Q1 (a), assumed 2026-12-02, not confirmed). The grid is one focus stop:
// the arrows grow or shrink the size, said in a polite live region; Enter inserts, Escape closes.
// On a touch screen the fields come first (§3.10).
import { useId, useState, type KeyboardEvent } from "react";
import { useT } from "../../i18n/useT";
import { AnchoredPopover, type Anchor } from "../ui/AnchoredPopover";
import { useTouch } from "../ui/touch";

/** The sweep grid's size (§Q1 (a)). */
export const PICKER_GRID = 8;
/** The fields' limits (§Q1 (a)): columns, then rows (the header included). */
export const MAX_COLUMNS = 20;
export const MAX_ROWS = 100;
/** The size highlighted as the picker opens (§3.4). */
export const DEFAULT_SIZE = 3;

const clamp = (n: number, max: number) => (Number.isFinite(n) ? Math.max(1, Math.min(max, Math.trunc(n))) : 1);

export function TableSizePicker({ anchor, onInsert, onClose }: { readonly anchor: Anchor; readonly onInsert: (columns: number, rows: number) => void; readonly onClose: (refocus: boolean) => void }) {
  const t = useT();
  const touch = useTouch();
  const [columns, setColumns] = useState(DEFAULT_SIZE);
  const [rows, setRows] = useState(DEFAULT_SIZE);
  const columnsId = useId();
  const rowsId = useId();
  const liveId = useId();
  const insert = () => {
    onInsert(clamp(columns, MAX_COLUMNS), clamp(rows, MAX_ROWS));
  };
  const onGridKey = (event: KeyboardEvent<HTMLDivElement>) => {
    const step: Record<string, readonly [number, number]> = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowDown: [0, 1], ArrowUp: [0, -1] };
    const move = step[event.key];
    if (move !== undefined) {
      event.preventDefault();
      setColumns((c) => clamp(Math.min(c, PICKER_GRID) + move[0], PICKER_GRID));
      setRows((r) => clamp(Math.min(r, PICKER_GRID) + move[1], PICKER_GRID));
    } else if (event.key === "Enter") {
      event.preventDefault();
      insert();
    }
  };
  const size = t("table.picker.size", { columns, rows });
  const spoken = t("table.picker.spoken", { columns, rows });
  const grid = (
    <div className="table-picker__sweep" key="grid">
      <div
        className="table-picker__grid"
        role="group"
        tabIndex={0}
        aria-label={t("table.picker.grid")}
        aria-describedby={liveId}
        {...(touch ? {} : { "data-autofocus": true })}
        onKeyDown={onGridKey}
      >
        {Array.from({ length: PICKER_GRID * PICKER_GRID }, (_, i) => {
          const c = (i % PICKER_GRID) + 1;
          const r = Math.floor(i / PICKER_GRID) + 1;
          return (
            <span
              key={i}
              aria-hidden="true"
              className={`table-picker__cell${c <= columns && r <= rows ? " table-picker__cell--on" : ""}`}
              data-columns={c}
              data-rows={r}
              onMouseEnter={() => {
                setColumns(c);
                setRows(r);
              }}
              onClick={() => {
                onInsert(c, r);
              }}
            />
          );
        })}
      </div>
      <p className="table-picker__size" aria-hidden="true">
        {size}
      </p>
      <p id={liveId} className="visually-hidden" aria-live="polite">
        {spoken}
      </p>
    </div>
  );
  const fields = (
    <form
      key="fields"
      className="table-picker__fields"
      onSubmit={(event) => {
        event.preventDefault();
        insert();
      }}
    >
      <label htmlFor={columnsId}>{t("table.picker.columns")}</label>
      <input
        id={columnsId}
        type="number"
        min={1}
        max={MAX_COLUMNS}
        value={columns}
        {...(touch ? { "data-autofocus": true } : {})}
        onChange={(event) => {
          setColumns(clamp(event.currentTarget.valueAsNumber, MAX_COLUMNS));
        }}
      />
      <label htmlFor={rowsId}>{t("table.picker.rows")}</label>
      <input
        id={rowsId}
        type="number"
        min={1}
        max={MAX_ROWS}
        value={rows}
        onChange={(event) => {
          setRows(clamp(event.currentTarget.valueAsNumber, MAX_ROWS));
        }}
      />
      <button type="submit" className="button button--primary">
        {t("table.picker.insert")}
      </button>
    </form>
  );
  return (
    <AnchoredPopover anchor={anchor} label={t("format.table")} className="table-picker" width={260} height={340} onClose={onClose}>
      {touch ? [fields, grid] : [grid, fields]}
    </AnchoredPopover>
  );
}
