import brand from "../config/brand.json";
import covers from "../config/covers.json";
import { DialogFrame } from "./DialogFrame";
import "../splash.css";

/** Decorative vector studies, not observations, charts or live feed indicators. */
function CoverArt({ style }: { style: string }) {
  if (style === "thread") {
    return (
      <svg viewBox="0 0 900 260" fill="none" aria-hidden="true" focusable="false">
        <path className="thread-shadow" d="M0 145H115C215 145 210 37 320 37C440 37 390 231 500 231C610 231 583 90 690 90H900" />
        <path className="thread-line" d="M0 136H115C215 136 210 28 320 28C440 28 390 222 500 222C610 222 583 81 690 81H900" />
        <circle className="thread-knot" cx="690" cy="81" r="6" />
      </svg>
    );
  }
  if (style === "specimen") {
    return (
      <svg viewBox="0 0 360 360" fill="none" aria-hidden="true" focusable="false">
        <g className="specimen-frame">
          <path d="M24 48V24H48M312 24H336V48M336 312V336H312M48 336H24V312" />
          <path d="M180 17V31M180 329V343M17 180H31M329 180H343" />
        </g>
        <g className="specimen-form">
          {Array.from({ length: 12 }, (_, index) => (
            <ellipse key={index} cx="180" cy="180" rx="116" ry="46" transform={`rotate(${index * 15} 180 180)`} />
          ))}
          <circle cx="180" cy="180" r="4" className="specimen-center" />
        </g>
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 420 460" fill="none" aria-hidden="true" focusable="false">
      <path className="book-field" d="M26 100L312 24V356L26 432Z" />
      <path className="book-fold" d="M312 24L394 100V432L312 356Z" />
      <g className="book-lines">
        {Array.from({ length: 14 }, (_, index) => {
          const y = 126 + index * 19;
          return <path key={index} d={`M54 ${y}L284 ${y - 61}L367 ${y + 16}`} />;
        })}
      </g>
      <path className="book-seam" d="M312 24V356" />
    </svg>
  );
}

export function Splash({ cover, onEnter, onAppearance, onCover }: {
  cover: string;
  onEnter: () => void;
  onAppearance: () => void;
  onCover: () => void;
}) {
  return (
    <main id="main-content" className="splash-screen" data-cover={cover}>
      <header className="splash-header" aria-hidden="true">
        <span className="splash-registration"><i /><i /><i /></span>
      </header>
      <section className="splash-home" aria-labelledby="splash-title">
        <div className="splash-copy">
          <h1 id="splash-title">{brand.name}</h1>
          <button className="splash-enter" type="button" onClick={onEnter}>
            Open workspace <span aria-hidden="true">↗</span>
          </button>
        </div>
        <div className="splash-art" aria-hidden="true"><CoverArt style={cover} /></div>
      </section>
      <footer className="splash-note">
        <span>Fictional data. No real trades.</span>
        <div className="splash-customize">
          <button className="text-action" type="button" onClick={onCover}>Change the cover</button>
          <button className="text-action" type="button" onClick={onAppearance}>Change the mood</button>
        </div>
      </footer>
    </main>
  );
}

export function CoverPanel({ selected, onSelect, onClose }: {
  selected: string;
  onSelect: (id: string) => void;
  onClose: () => void;
}) {
  return (
    <DialogFrame className="flow-dialog cover-dialog" labelledBy="cover-title" onClose={onClose}>
      <header className="settings-header">
        <h2 id="cover-title">Choose a cover</h2>
        <button className="icon-button" type="button" aria-label="Close cover choices" onClick={onClose}>×</button>
      </header>
      <div className="cover-choices" role="group" aria-label="Splash designs">
        {covers.styles.map((style) => (
          <button type="button" key={style.id} aria-pressed={selected === style.id} onClick={() => { onSelect(style.id); onClose(); }}>
            <span className="cover-thumbnail" data-cover={style.id} aria-hidden="true">
              <span>{brand.name}</span><CoverArt style={style.id} />
            </span>
            <span className="cover-choice-label"><strong>{style.label}</strong><span aria-hidden="true">{selected === style.id ? "✓" : "↗"}</span></span>
            <small>{style.description}</small>
          </button>
        ))}
      </div>
    </DialogFrame>
  );
}
