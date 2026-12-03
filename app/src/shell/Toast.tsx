// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { useT } from "../i18n/useT";

export interface ToastMessage {
  readonly text: string;
  /** Undo, for a change that can be taken back (06: completing a recurring task). */
  readonly undo?: () => void;
}

const Context = createContext<((message: ToastMessage) => void) | null>(null);

/** How long a toast stays, in milliseconds. */
export const TOAST_MS = 6000;

/** One toast at a time, announced politely, with an optional Undo. */
export function ToastProvider({ children }: { readonly children: ReactNode }) {
  const t = useT();
  const [message, setMessage] = useState<(ToastMessage & { readonly id: number }) | null>(null);
  const show = useCallback((next: ToastMessage) => {
    setMessage({ ...next, id: Date.now() });
  }, []);

  useEffect(() => {
    if (message === null) return;
    const timer = window.setTimeout(() => {
      setMessage(null);
    }, TOAST_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [message]);

  const value = useMemo(() => show, [show]);
  return (
    <Context value={value}>
      {children}
      <div className="toast-region" role="status" aria-live="polite">
        {message !== null && (
          <div className="toast" key={message.id}>
            <span>{message.text}</span>
            {message.undo !== undefined && (
              <button
                type="button"
                className="toast__undo"
                onClick={() => {
                  message.undo?.();
                  setMessage(null);
                }}
              >
                {t("toast.undo")}
              </button>
            )}
          </div>
        )}
      </div>
    </Context>
  );
}

/** Hands an existing toast function to a separate React root (the editor's query widgets). */
export function ToastBridge({ show, children }: { readonly show: (message: ToastMessage) => void; readonly children: ReactNode }) {
  return <Context value={show}>{children}</Context>;
}

export function useToast(): (message: ToastMessage) => void {
  const show = use(Context);
  if (show === null) throw new Error("useToast outside ToastProvider");
  return show;
}
