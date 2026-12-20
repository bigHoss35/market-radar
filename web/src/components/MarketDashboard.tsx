import { useEffect, useMemo, useRef, useState } from "react";
import { loadMarketDashboard, loadMarketReplay, loadPaperLab } from "../api";
import { formatFriendlyTime, formatUtcTime } from "../format";
import type {
  DemoBundle,
  MarketDashboardSnapshot,
  MarketReplayPoint,
  MarketReplayResponse,
  PaperLabResponse
} from "../types";

const PLAYBACK_INTERVAL_MS = 650;

export function MarketDashboard({
  mode,
  selectedSymbol,
  view,
  onSelectSymbol,
  onViewChange
}: {
  mode: DemoBundle["mode"];
  selectedSymbol: string | null;
  view: "price" | "replay" | "evidence" | "simulation";
  onSelectSymbol: (symbol: string | null) => void;
  onViewChange: (view: "price" | "replay" | "evidence" | "simulation") => void;
}) {
  const [snapshot, setSnapshot] = useState<MarketDashboardSnapshot | null>(null);
  const [replay, setReplay] = useState<MarketReplayResponse | null>(null);
  const [paperLab, setPaperLab] = useState<PaperLabResponse | null>(null);
  const [basicsOpen, setBasicsOpen] = useState(false);
  const [playhead, setPlayhead] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [followingLive, setFollowingLive] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const mainRef = useRef<HTMLElement>(null);

  useEffect(() => {
    mainRef.current?.focus();
    window.scrollTo({ top: 0, behavior: "instant" });
    if (view !== "replay") setPlaying(false);
  }, [selectedSymbol, view]);

  const selected = useMemo(
    () =>
      snapshot?.instruments.find((instrument) => instrument.symbol === selectedSymbol),
    [selectedSymbol, snapshot]
  );

  useEffect(() => {
    const controller = new AbortController();
    let refreshing = false;
    const refresh = async () => {
      if (refreshing) return;
      refreshing = true;
      try {
        const nextSnapshot = await loadMarketDashboard(mode, controller.signal);
        setSnapshot(nextSnapshot);
        setLoadError(null);
      } catch (error) {
        if (!controller.signal.aborted) {
          setLoadError(error instanceof Error ? error.message : "The market feed is unavailable.");
        }
      } finally {
        refreshing = false;
      }
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 1_500);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
  }, [mode]);

  useEffect(() => {
    if (!selected?.issuer_id || snapshot?.sequence === undefined) return;
    const controller = new AbortController();
    void loadMarketReplay(mode, selected.issuer_id, controller.signal)
      .then((nextReplay) => {
        setReplay(nextReplay);
        setPlayhead((current) =>
          followingLive
            ? Math.max(0, nextReplay.points.length - 1)
            : Math.min(current, Math.max(0, nextReplay.points.length - 1))
        );
        setLoadError(null);
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted) {
          setLoadError(error instanceof Error ? error.message : "Replay is unavailable.");
        }
      });
    return () => controller.abort();
  }, [followingLive, mode, selected?.issuer_id, snapshot?.sequence]);

  useEffect(() => {
    if (view !== "simulation" || snapshot?.sequence === undefined) return;
    const controller = new AbortController();
    void loadPaperLab(mode, controller.signal)
      .then((nextPaperLab) => {
        setPaperLab(nextPaperLab);
        setLoadError(null);
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted) {
          setLoadError(error instanceof Error ? error.message : "Paper Lab is unavailable.");
        }
      });
    return () => controller.abort();
  }, [mode, snapshot?.sequence, view]);

  useEffect(() => {
    if (view !== "replay" || !playing || !replay || replay.points.length < 2) return;
    const timer = window.setInterval(() => {
      setPlayhead((current) => {
        const last = replay.points.length - 1;
        const next = Math.min(current + 1, last);
        if (next === last) {
          setPlaying(false);
          setFollowingLive(true);
        }
        return next;
      });
    }, PLAYBACK_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [playing, replay, view]);

  const currentPoint = replay?.points[playhead];
  useEffect(() => {
    // Inspection is a fixed moment, even when entered from the moving live edge.
    if (view === "evidence" && currentPoint) setFollowingLive(false);
  }, [view, Boolean(currentPoint)]);
  const displayPrice = currentPoint?.price ?? selected?.last_price ?? 0;
  const firstPrice = replay?.points[0]?.price ?? displayPrice;
  const displayChange =
    firstPrice === 0 ? 0 : ((displayPrice - firstPrice) / firstPrice) * 100;
  const atLiveEdge = Boolean(replay?.points.length) && playhead === replay!.points.length - 1;
  const chartValues = replay?.points.map((point) => point.price) ?? selected?.sparkline ?? [];

  const movePlayhead = (next: number) => {
    if (!replay?.points.length) return;
    setPlaying(false);
    setFollowingLive(false);
    setPlayhead(Math.max(0, Math.min(next, replay.points.length - 1)));
  };

  const jumpToLiveEdge = () => {
    if (!replay?.points.length) return;
    setPlaying(false);
    setFollowingLive(true);
    setPlayhead(replay.points.length - 1);
  };

  const togglePlayback = () => {
    if (!replay || replay.points.length < 2) return;
    if (playing) {
      setPlaying(false);
      return;
    }
    if (atLiveEdge) setPlayhead(0);
    setFollowingLive(false);
    setPlaying(true);
  };

  return (
    <main id="main-content" className="market-dashboard" tabIndex={-1} ref={mainRef}>
      <p className="demo-context"><span aria-hidden="true" />Fictional data · no real trades</p>
      {selectedSymbol ? (
        <nav className="exploration-trail" aria-label="Stock path">
          <button type="button" onClick={() => view === "price" ? onSelectSymbol(null) : onViewChange(view === "evidence" ? "replay" : "price")}>
            ← {view === "price" ? "All companies" : view === "evidence" ? "Replay" : selected?.company_name ?? "Company"}
          </button>
          {view !== "price" && <span aria-current="page">{view === "replay" ? "Replay the day" : view === "evidence" ? "Inside this moment" : "Simulation"}</span>}
        </nav>
      ) : (
        <section className="company-intro" aria-labelledby="market-title">
          <p className="eyebrow">Take a closer look</p>
          <h1 id="market-title">Start with a company.</h1>
          <button className="text-action" type="button" aria-expanded={basicsOpen} aria-controls="trading-basics" onClick={() => setBasicsOpen((open) => !open)}>{basicsOpen ? "Close guide" : "New to stocks?"}</button>
        </section>
      )}

      {basicsOpen && (
        <section id="trading-basics" className="basics-guide" aria-label="Stock basics">
          <dl>
            <div><dt>A stock</dt><dd>A small ownership share in a company.</dd></div>
            <div><dt>The price</dt><dd>The amount for one share. The line shows how it changed.</dd></div>
            <div><dt>This workspace</dt><dd>Made-up companies and practice money. Replay lets you revisit earlier moments.</dd></div>
          </dl>
        </section>
      )}

      {loadError && (
        <div className="notice notice-neutral" role="status">
          Prices could not be refreshed. The last saved view remains visible. {loadError}
        </div>
      )}

      {!snapshot ? (
        <section className="market-loading" aria-live="polite">Loading companies…</section>
      ) : !selectedSymbol ? (
        <section className="company-picker" aria-label="Choose a company">
          {snapshot.instruments.map((instrument, index) => (
            <button key={instrument.listing_id} type="button" onClick={() => onSelectSymbol(instrument.symbol)}>
              <span className="company-index" aria-hidden="true">{String(index + 1).padStart(2, "0")}</span>
              <span className="company-name">{instrument.company_name}<small>{instrument.symbol}</small></span>
              <span className="company-arrow" aria-hidden="true">↗</span>
            </button>
          ))}
        </section>
      ) : !selected ? (
        <p role="status">That company is not in this demo. Choose All companies to return.</p>
      ) : !replay || !currentPoint ? (
        <section className="market-loading" aria-live="polite">Opening the price history…</section>
      ) : (
        <>
          <section className="market-focus" aria-labelledby="selected-stock-title">
            <header>
              <div>
                <p className="market-symbol">{selected.symbol}</p>
                <h1 id="selected-stock-title">{selected.company_name}</h1>
              </div>
              {view !== "simulation" && <div className="market-price" aria-live="polite">
                <small>Per share</small>
                <strong>${displayPrice.toFixed(2)}</strong>
                <span className={displayChange >= 0 ? "price-up" : "price-down"}>
                  {displayChange >= 0 ? "+" : ""}{displayChange.toFixed(2)}% from start
                </span>
              </div>}
            </header>

            {(view === "price" || view === "replay") && <>
            <Sparkline
              values={chartValues}
              activeIndex={playhead}
              positive={displayChange >= 0}
            />
            <div className="chart-scale" aria-label="Chart time range">
              <span>{formatFriendlyTime(replay.points[0]?.source_event_time_utc ?? replay.points[0]?.received_at_utc ?? currentPoint.received_at_utc)}</span>
              <span>Price per share · ET</span>
              <span>{formatFriendlyTime(replay.points.at(-1)?.source_event_time_utc ?? replay.points.at(-1)?.received_at_utc ?? currentPoint.received_at_utc)}</span>
            </div>

            </>}

            {view === "replay" && (
              <div className="market-reveal">


                <section className="replay-console" aria-labelledby="replay-title">
                  <div className="replay-heading">
                    <div>
                      <h2 id="replay-title">Replay</h2>
                    </div>
                    <span className={atLiveEdge ? "edge-badge is-live" : "edge-badge"}>
                      {atLiveEdge ? "Latest" : `${playhead + 1} / ${replay.points.length}`}
                    </span>
                  </div>

                  <input
                    className="replay-slider"
                    type="range"
                    min="0"
                    max={Math.max(0, replay.points.length - 1)}
                    step="1"
                    value={playhead}
                    aria-label="Replay playhead"
                    onChange={(event) => movePlayhead(Number(event.currentTarget.value))}
                  />

                  <div className="replay-controls">
                    <button type="button" onClick={() => movePlayhead(0)} disabled={playhead === 0} aria-label="Go to first observation">First</button>
                    <button type="button" onClick={() => movePlayhead(playhead - 1)} disabled={playhead === 0} aria-label="Back to previous observation">Back</button>
                    <button className="replay-play" type="button" onClick={togglePlayback} aria-label={playing ? "Pause replay" : "Play replay"}>
                      {playing ? "Pause" : "Play"}
                    </button>
                    <button type="button" onClick={() => movePlayhead(playhead + 1)} disabled={atLiveEdge} aria-label="Next observation">Next</button>
                    <button type="button" onClick={jumpToLiveEdge} disabled={atLiveEdge} aria-label="Latest observation">Latest</button>
                  </div>
                </section>

                <button className="thread-action" type="button" onClick={() => { setPlaying(false); onViewChange("evidence"); }}>Read this moment<span aria-hidden="true">↗</span></button>
              </div>
            )}

            {view === "evidence" && <>
                <section className="semantic-moment" aria-labelledby="semantic-state-title">
                  <div>
                    <p className="eyebrow">Pattern</p>
                    <h2 id="semantic-state-title">{currentPoint.semantic_state}</h2>
                  </div>
                  <div className="state-chips" aria-label="Semantic context">
                    <span>{currentPoint.session_state}</span>
                    <span>{transitionLabel(currentPoint.transition.status)}</span>
                  </div>
                </section>
                <div className="quote-row">
                  <div><span>Buyer offers</span><strong>{formatQuote(currentPoint.bid_price)}</strong></div>
                  <div><span>Seller asks</span><strong>{formatQuote(currentPoint.ask_price)}</strong></div>
                  <div><span>Shares traded</span><strong>{currentPoint.volume?.toLocaleString() ?? "Not supplied"}</strong></div>
                  <div><span>Source time</span><strong>{formatFriendlyTime(currentPoint.source_event_time_utc ?? currentPoint.received_at_utc)}</strong></div>
                </div>
              <div className="stock-drilldown">
                <section>
                  <p className="eyebrow">Identity</p>
                  <h2>What this symbol means</h2>
                  <ol>
                    <li><span>Company</span><strong>{selected.company_name}</strong><code>{selected.issuer_id}</code></li>
                    <li><span>Share</span><strong>{selected.security_name}</strong><code>{selected.security_id}</code></li>
                    <li><span>Symbol</span><strong>{selected.symbol} on {selected.venue}</strong><code>{selected.listing_id}</code></li>
                    <li><span>Category</span><strong>{selected.sector} · {selected.industry}</strong><code>set by rules</code></li>
                  </ol>
                </section>
                <section>
                  <p className="eyebrow">Source</p>
                  <h2>Where this came from</h2>
                  <dl>
                    <div><dt>Source</dt><dd>{replay.source.name}</dd></div>
                    <div><dt>Covers</dt><dd>{replay.source.coverage}</dd></div>
                    <div><dt>Market time</dt><dd>{formatUtcTime(currentPoint.source_event_time_utc ?? currentPoint.received_at_utc)}</dd></div>
                    <div><dt>Saved at</dt><dd>{formatUtcTime(currentPoint.received_at_utc)}</dd></div>
                    <div><dt>Rules</dt><dd><code>{shortFingerprint(currentPoint.state_lineage.policy_fingerprint)}</code></dd></div>
                    <div><dt>Pattern</dt><dd>{transitionExplanation(currentPoint.transition)}</dd></div>
                    <div><dt>Based on</dt><dd>{currentPoint.state_lineage.evidence_event_ids.length} updates</dd></div>
                  </dl>
                  <p className="plain-note">One source. Not a verified fact.</p>
                </section>
              </div>
            </>}
            {view === "price" && <div className="stock-next">
              <button className="thread-action" type="button" onClick={() => onViewChange("replay")}>Replay this day<span aria-hidden="true">↗</span></button>
              <button className="text-action" type="button" onClick={() => onViewChange("simulation")}>Explore a simulation</button>
            </div>}
            {view === "simulation" && (paperLab ? <PaperLabCard lab={paperLab} /> : <p role="status">Loading the whole-day simulation…</p>)}
          </section>
        </>
      )}
    </main>
  );
}

function PaperLabCard({ lab }: { lab: PaperLabResponse }) {
  const profit = lab.net_profit_loss_micros / 1_000_000;
  const recent = lab.actions.slice(-4).reverse();
  return (
    <section className="paper-lab" aria-labelledby="paper-lab-title">
      <header>
        <div>
          <p className="eyebrow">Simulated money · whole portfolio</p>
          <h2 id="paper-lab-title">A day of testing ideas</h2>
          <p>Across all four fictional stocks, not just this company.</p>
        </div>
      </header>
      <div className="paper-reveal">
          <div className="paper-summary">
            <div><span>Value</span><strong>{formatMicros(lab.ending_net_liquidation_micros)}</strong></div>
            <div><span>Change</span><strong className={profit >= 0 ? "price-up" : "price-down"}>{profit >= 0 ? "+" : ""}{formatMicros(lab.net_profit_loss_micros)}</strong></div>
            <div><span>Actions</span><strong>{lab.accepted_actions}</strong></div>
            <div><span>Largest dip</span><strong>{(lab.maximum_drawdown_basis_points / 100).toFixed(2)}%</strong></div>
          </div>
          <div className="paper-details">
            <section>
              <h3>Rules</h3>
              <ul className="algorithm-list">
                {lab.algorithms.map((algorithm) => (
                  <li key={algorithm.id}><span>{algorithm.role}</span><strong>{friendlyAlgorithm(algorithm.id)}</strong><p>{algorithm.objective}</p></li>
                ))}
              </ul>
            </section>
            <section>
              <h3>What it did</h3>
              {recent.length === 0 ? <p className="plain-note">No action crossed its boundary.</p> : (
                <ol className="decision-list">
                  {recent.map((action) => (
                    <li key={action.action_id}>
                      <span className={action.accepted ? "decision-accepted" : "decision-rejected"}>{action.accepted ? "accepted" : "rejected"}</span>
                      <strong>{action.side.toUpperCase()} {action.quantity} · {action.listing_id.replace("listing:FICTIONAL-", "")}</strong>
                      <p>{action.rationale}</p>
                      <small>{action.decision_reason}</small>
                    </li>
                  ))}
                </ol>
              )}
            </section>
            <section className="eod-review">
              <h3>Day summary</h3>
              <p>{lab.end_of_day.summary}</p>
              <p className="plain-note">Report <code>{shortFingerprint(lab.lineage.report_fingerprint)}</code></p>
            </section>
          </div>
        </div>
    </section>
  );
}

function transitionLabel(status: MarketReplayPoint["transition"]["status"]): string {
  if (status === "initial") return "Started";
  if (status === "self") return "Same";
  if (status === "valid") return "Changed";
  return "Blocked";
}

function transitionExplanation(transition: MarketReplayPoint["transition"]): string {
  if (transition.status === "initial") return `Initialized as ${transition.candidate_state}`;
  if (transition.status === "self") return `${transition.candidate_state} continued`;
  if (transition.status === "valid") {
    return `${transition.previous_state ?? "Unknown"} → ${transition.candidate_state} accepted`;
  }
  return `${transition.previous_state ?? "Unknown"} retained; ${transition.candidate_state} rejected`;
}

function formatQuote(value: number | null): string {
  return value === null ? "Not supplied" : `$${value.toFixed(2)}`;
}

function formatMicros(value: number): string {
  return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" }).format(value / 1_000_000);
}

function friendlyAlgorithm(value: string): string {
  const labels: Record<string, string> = {
    momentum: "Follow the move",
    "mean-reversion": "Return toward normal",
    "volatility-avoidance": "Avoid wild swings",
    "do-nothing": "Do nothing"
  };
  return labels[value] ?? value.replaceAll("-", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
}

function shortFingerprint(value: string): string {
  return value.length > 20 ? `${value.slice(0, 16)}…` : value;
}

function storageSummary(replay: MarketReplayResponse): string {
  if (replay.storage.compressed_bytes === 0) {
    return "Browser-only preview; these generated points are not persisted.";
  }
  const saved = replay.storage.saved_bytes.toLocaleString();
  return `${replay.storage.compressed_bytes.toLocaleString()} stored bytes; ${saved} bytes avoided. Every point is an immutable fictional observation with a receipt.`;
}

function Sparkline({
  values,
  activeIndex,
  positive
}: {
  values: number[];
  activeIndex: number;
  positive: boolean;
}) {
  const width = 900;
  const height = 230;
  const safeValues = values.length ? values : [0];
  const minimum = Math.min(...safeValues);
  const maximum = Math.max(...safeValues);
  const range = maximum - minimum || 1;
  const coordinates = safeValues.map((value, index) => ({
    x: (index / Math.max(1, safeValues.length - 1)) * width,
    y: height - 18 - ((value - minimum) / range) * (height - 36)
  }));
  const toPoints = (items: typeof coordinates) =>
    items.map(({ x, y }) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
  const clampedIndex = Math.min(activeIndex, coordinates.length - 1);
  const current = coordinates[clampedIndex] ?? { x: 0, y: height / 2 };

  return (
    <div className={`market-chart ${positive ? "is-positive" : "is-negative"}`} aria-label="Fictional stored price path">
      <svg viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" role="img" aria-label="Replay price movement and selected observation">
        <polyline className="market-chart-context" points={toPoints(coordinates)} fill="none" vectorEffect="non-scaling-stroke" />
        <polyline className="market-chart-active" points={toPoints(coordinates.slice(0, clampedIndex + 1))} fill="none" vectorEffect="non-scaling-stroke" />
        <line className="market-chart-playhead" x1={current.x} x2={current.x} y1="8" y2={height - 8} />
        <circle className="market-chart-point" cx={current.x} cy={current.y} r="6" />
      </svg>
    </div>
  );
}
