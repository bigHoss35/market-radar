import { useEffect, useId, useRef, useState, type ReactNode } from "react";

type Topic = {
  id: string;
  label: string;
  hint?: string;
} & ({ content: ReactNode; onOpen?: never } | { onOpen: () => void; content?: never });

/** A single branch at a time; returning restores the topic's keyboard focus. */
export function TopicExplorer({
  topics,
  menuLabel = "Model topics",
  backLabel = "All topics",
  menuFooter
}: {
  topics: Topic[];
  menuLabel?: string;
  backLabel?: string;
  menuFooter?: ReactNode;
}) {
  const [selected, setSelected] = useState<string | null>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const previous = useRef<string | null>(null);
  const topic = topics.find((item) => item.id === selected);
  const titleId = useId();

  useEffect(() => {
    if (selected) titleRef.current?.focus();
    else if (previous.current) buttons.current.get(previous.current)?.focus();
    previous.current = selected;
  }, [selected]);

  return topic ? (
    <section className="quiet-detail" aria-labelledby={titleId}>
      <button className="panel-back topic-back" type="button" onClick={() => setSelected(null)}>
        <span aria-hidden="true">← </span>{backLabel}
      </button>
      <h3 className="topic-heading" id={titleId} ref={titleRef} tabIndex={-1}>{topic.label}</h3>
      {topic.content}
    </section>
  ) : (
    <>
      <nav className="topic-menu quiet-index" aria-label={menuLabel}>
        {topics.map((item, index) => (
          <button
            key={item.id}
            type="button"
            ref={(element) => {
              if (element) buttons.current.set(item.id, element);
              else buttons.current.delete(item.id);
            }}
            onClick={() => item.onOpen ? item.onOpen() : setSelected(item.id)}
          >
            <span className="quiet-index-number" aria-hidden="true">{String(index + 1).padStart(2, "0")}</span>
            <span className="quiet-index-label">{item.label}{item.hint && <> <small>{item.hint}</small></>}</span>
            <span className="quiet-index-arrow" aria-hidden="true">↗</span>
          </button>
        ))}
      </nav>
      {menuFooter}
    </>
  );
}
