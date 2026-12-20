import { useEffect, useRef, useState } from "react";
import glossary from "../config/glossary.json";
import { DialogFrame } from "./DialogFrame";

export function GlossaryPanel({ onClose }: { onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState(glossary.categories[0]!);
  const [selected, setSelected] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const previous = useRef<string | null>(null);
  const entry = glossary.terms.find((term) => term.id === selected);
  const search = query.trim().toLocaleLowerCase();
  const terms = glossary.terms.filter((term) => search
    ? [term.term, term.meaning, ...term.aliases].join(" ").toLocaleLowerCase().includes(search)
    : term.category === category);

  useEffect(() => {
    if (selected) heading.current?.focus();
    else if (previous.current) buttons.current.get(previous.current)?.focus();
    previous.current = selected;
  }, [selected]);

  return (
    <DialogFrame className="flow-dialog glossary-dialog" labelledBy="glossary-title" onClose={onClose}>
      <header className="settings-header">
        <h2 id="glossary-title">In plain English</h2>
        <button className="icon-button" type="button" onClick={onClose} aria-label="Close glossary">×</button>
      </header>
      {entry ? (
        <section className="glossary-definition" aria-labelledby="glossary-term">
          <button className="panel-back topic-back" type="button" onClick={() => setSelected(null)}><span aria-hidden="true">← </span>All words</button>
          <h3 id="glossary-term" className="topic-heading" ref={heading} tabIndex={-1}>{entry.term}</h3>
          <p>{entry.meaning}</p>
          <p className="glossary-example">{entry.example}</p>
          {entry.source && <a href={entry.source} target="_blank" rel="noreferrer">Read more at Investor.gov ↗</a>}
        </section>
      ) : (
        <>
          <label className="sr-only" htmlFor="glossary-search">Find a word</label>
          <input id="glossary-search" className="glossary-search" type="search" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Find a word, like spread…" />
          {!search && <nav className="panel-tabs glossary-categories" aria-label="Glossary categories">
            {glossary.categories.map((item) => <button key={item} type="button" aria-pressed={category === item} onClick={() => setCategory(item)}>{item}</button>)}
          </nav>}
          <div className="topic-menu" aria-label="Glossary words">
            {terms.map((term) => <button key={term.id} type="button" ref={(element) => { if (element) buttons.current.set(term.id, element); else buttons.current.delete(term.id); }} onClick={() => setSelected(term.id)}>{term.term}<span aria-hidden="true">↗</span></button>)}
          </div>
          <p className="glossary-count" role="status">{terms.length ? `${terms.length} ${terms.length === 1 ? "word" : "words"}` : "No match. Try another word or clear the search."}</p>
          {search && <button className="text-action" type="button" onClick={() => setQuery("")}>Clear search</button>}
        </>
      )}
      <p className="plain-note">For learning, not trading advice. Examples are illustrative.</p>
    </DialogFrame>
  );
}
