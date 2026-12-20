import { useEffect, useRef, useState, type ReactNode } from "react";

interface Topic {
  id: string;
  label: string;
  content: ReactNode;
}

/** A single branch at a time; returning restores the topic's keyboard focus. */
export function TopicExplorer({ topics }: { topics: Topic[] }) {
  const [selected, setSelected] = useState<string | null>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const previous = useRef<string | null>(null);
  const topic = topics.find((item) => item.id === selected);

  useEffect(() => {
    if (selected) titleRef.current?.focus();
    else if (previous.current) buttons.current.get(previous.current)?.focus();
    previous.current = selected;
  }, [selected]);

  return topic ? (
    <section aria-labelledby="topic-title">
      <button className="panel-back topic-back" type="button" onClick={() => setSelected(null)}>
        <span aria-hidden="true">← </span>All topics
      </button>
      <h3 className="topic-heading" id="topic-title" ref={titleRef} tabIndex={-1}>{topic.label}</h3>
      {topic.content}
    </section>
  ) : (
    <nav className="topic-menu" aria-label="Model topics">
      {topics.map((item) => (
        <button
          key={item.id}
          type="button"
          ref={(element) => {
            if (element) buttons.current.set(item.id, element);
            else buttons.current.delete(item.id);
          }}
          onClick={() => setSelected(item.id)}
        >
          {item.label}<span aria-hidden="true">↗</span>
        </button>
      ))}
    </nav>
  );
}
