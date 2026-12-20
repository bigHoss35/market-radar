import styles from "../config/appearance.json";
import { DialogFrame } from "./DialogFrame";

export function AppearancePanel({ selected, onSelect, onClose }: {
  selected: string;
  onSelect: (id: string) => void;
  onClose: () => void;
}) {
  return (
    <DialogFrame className="flow-dialog appearance-dialog" labelledBy="appearance-title" onClose={onClose}>
      <header className="settings-header">
        <h2 id="appearance-title">Change the mood</h2>
        <button className="icon-button" type="button" aria-label="Close appearance" onClick={onClose}>×</button>
      </header>
      <div className="appearance-choices" role="group" aria-label="Visual styles">
        {styles.styles.map((style) => (
          <button type="button" key={style.id} aria-pressed={selected === style.id} onClick={() => onSelect(style.id)}>
            <span className="appearance-swatch" style={{ background: style.tokens.canvas, borderColor: style.tokens.accent, color: style.tokens.accent, fontFamily: style.tokens["font-heading"] }} aria-hidden="true">Aa</span>
            <span><strong>{style.label}</strong><small>{style.description}</small></span>
            <span className="appearance-selected" aria-hidden="true">{selected === style.id ? "✓" : ""}</span>
          </button>
        ))}
      </div>
      <button className="thread-action" type="button" onClick={onClose}>Keep this mood<span aria-hidden="true">→</span></button>
    </DialogFrame>
  );
}
