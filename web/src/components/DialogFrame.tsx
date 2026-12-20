import { createContext, useContext, useEffect, useRef, type ReactNode } from "react";

export const EmbeddedPanelContext = createContext(false);

/** Native modality keeps focus and pointer input inside the active tool. */
export function DialogFrame({ className, labelledBy, onClose, children }: {
  className: string;
  labelledBy: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const embedded = useContext(EmbeddedPanelContext);

  useEffect(() => {
    if (embedded) return;
    const dialog = ref.current!;
    const opener = document.activeElement;
    const previousOverflow = document.body.style.overflow;
    dialog.showModal();
    document.body.style.overflow = "hidden";
    return () => {
      dialog.close();
      document.body.style.overflow = previousOverflow;
      if (opener instanceof HTMLElement && opener !== document.body && opener.isConnected) {
        opener.focus();
      } else {
        document.getElementById("explore-trigger")?.focus();
      }
    };
  }, [embedded]);

  if (embedded) return <section className={`embedded-panel ${className}`} aria-labelledby={labelledBy}>{children}</section>;

  return (
    <dialog
      ref={ref}
      className={`app-dialog ${className}`}
      aria-labelledby={labelledBy}
      onCancel={(event) => { event.preventDefault(); onClose(); }}
    >
      {children}
    </dialog>
  );
}
