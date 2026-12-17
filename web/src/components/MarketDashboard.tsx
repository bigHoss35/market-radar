import { useEffect, useMemo, useState } from "react";
import { loadMarketDashboard, loadMarketReplay } from "../api";
import { formatFriendlyTime, formatUtcTime } from "../format";
import type {
  DemoBundle,
  MarketDashboardSnapshot,
  MarketReplayResponse
} from "../types";

const PLAYBACK_INTERVAL_MS = 650;

export function MarketDashboard({
  mode,
  onOpenReplay
}: {
  mode: DemoBundle["mode"];
  onOpenReplay: () => void;
}) {
  const [snapshot, setSnapshot] = useState<MarketDashboardSnapshot | null>(null);
  const [replay, setReplay] = useState<MarketReplayResponse | null>(null);
  const [selectedSymbol, setSelectedSymbol] = useState("XYZF");
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [playhead, setPlayhead] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [followingLive, setFollowingLive] = useState(true);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      const [nextSnapshot, nextReplay] = await Promise.all([
        loadMarketDashboard(mode),
        loadMarketReplay(mode)
      ]);
      if (!active) return;
      setSnapshot(nextSnapshot);
      setReplay(nextReplay);
      setPlayhead((current) =>
        followingLive
          ? Math.max(0, nextReplay.points.length - 1)
          : Math.min(current, Math.max(0, nextReplay.points.length - 1))
      );
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 1_500);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [followingLive, mode]);

  useEffect(() => {
    if (!playing || !replay || replay.points.length < 2) return;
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
  }, [playing, replay]);

  const selected = useMemo(
    () =>
      snapshot?.instruments.find((instrument) => instrument.symbol === selectedSymbol) ??
      snapshot?.instruments[0],
    [selectedSymbol, snapshot]
  );
  const currentPoint = replay?.points[playhead];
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
    <main id="main-content" className="market-dashboard">
      <section className="market-intro" aria-labelledby="market-title">
        <div>
          <p className="eyebrow">Observe first</p>
          <h1 id="market-title">Market now</h1>
          <p>Watch a fictional session arrive, then move backward through exactly what was stored.</p>
        </div>
        <div className="stream-status" aria-live="polite">
          <span className="live-dot" aria-hidden="true" />
          <div>
            <strong>{feedModeLabel(snapshot?.mode)}</strong>
            <small>{snapshot ? `Stored update ${snapshot.sequence}` : "Preparing the feed…"}</small>
          </div>
        </div>
      </section>

      {!snapshot || !selected || !replay || !currentPoint ? (
        <section className="market-loading" aria-live="polite">Preparing the market view…</section>
      ) : (
        <>
          <section className="watch-strip" aria-label="Choose a stock to inspect">
            {snapshot.instruments.map((instrument) => (
              <button
                key={instrument.listing_id}
                type="button"
                className={instrument.symbol === selected.symbol ? "is-selected" : ""}
                aria-pressed={instrument.symbol === selected.symbol}
                onClick={() => {
                  setSelectedSymbol(instrument.symbol);
                  setDetailsOpen(false);
                }}
              >
                <span><strong>{instrument.symbol}</strong><small>{instrument.company_name}</small></span>
                <span className="watch-price">${instrument.last_price.toFixed(2)}</span>
                <span className={instrument.change_percent >= 0 ? "price-up" : "price-down"}>
                  {instrument.change_percent >= 0 ? "+" : ""}{instrument.change_percent.toFixed(2)}%
                </span>
              </button>
            ))}
          </section>

          <section className="market-focus" aria-labelledby="selected-stock-title">
            <header>
              <div>
                <p className="market-symbol">{selected.symbol} <span>{selected.venue}</span></p>
                <h2 id="selected-stock-title">{selected.company_name}</h2>
                <p>{selected.security_name}</p>
              </div>
              <div className="market-price" aria-live="polite">
                <strong>${displayPrice.toFixed(2)}</strong>
                <span className={displayChange >= 0 ? "price-up" : "price-down"}>
                  {displayChange >= 0 ? "+" : ""}{displayChange.toFixed(2)}% in this replay
                </span>
              </div>
            </header>

            <Sparkline
              values={chartValues}
              activeIndex={playhead}
              positive={displayChange >= 0}
            />

            <section className="replay-console" aria-labelledby="replay-title">
              <div className="replay-heading">
                <div>
                  <p className="eyebrow">Stored session</p>
                  <h3 id="replay-title">Replay the feed</h3>
                </div>
                <span className={atLiveEdge ? "edge-badge is-live" : "edge-badge"}>
                  {atLiveEdge ? "Live edge" : `Observation ${playhead + 1} of ${replay.points.length}`}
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
                <button type="button" onClick={() => movePlayhead(playhead - 1)} disabled={playhead === 0} aria-label="Previous observation">Back</button>
                <button className="replay-play" type="button" onClick={togglePlayback} aria-label={playing ? "Pause replay" : "Play replay"}>
                  {playing ? "Pause" : "Play"}
                </button>
                <button type="button" onClick={() => movePlayhead(playhead + 1)} disabled={atLiveEdge} aria-label="Next observation">Next</button>
                <button type="button" onClick={jumpToLiveEdge} disabled={atLiveEdge} aria-label="Jump to live edge">Live</button>
              </div>

              <div className="replay-facts">
                <span><small>Source event</small>{formatUtcTime(currentPoint.source_event_time_utc ?? currentPoint.received_at_utc)}</span>
                <span><small>Received</small>{formatUtcTime(currentPoint.received_at_utc)}</span>
                <span><small>Stored point</small>{currentPoint.sequence}</span>
                <span><small>Replay pack</small>{replay.storage.compression}</span>
              </div>
              <p className="replay-storage-note">
                {storageSummary(replay)}
              </p>
            </section>

            <div className="quote-row">
              <div><span>Bid</span><strong>{formatQuote(selected.bid_price)}</strong></div>
              <div><span>Ask</span><strong>{formatQuote(selected.ask_price)}</strong></div>
              <div><span>State</span><strong>{selected.semantic_state}</strong></div>
              <div><span>Selected</span><strong>{formatFriendlyTime(currentPoint.received_at_utc)}</strong></div>
            </div>

            <div className="market-actions">
              <button className="button button-primary" type="button" onClick={() => setDetailsOpen((open) => !open)}>
                {detailsOpen ? "Show less" : "Explore this stock"}
              </button>
              <button className="button button-quiet" type="button" onClick={onOpenReplay}>
                Trace why
              </button>
            </div>

            {detailsOpen && (
              <div className="stock-drilldown">
                <section>
                  <p className="eyebrow">What this is</p>
                  <h3>A company, a security, and a listing</h3>
                  <ol>
                    <li><span>Company</span><strong>{selected.company_name}</strong><code>{selected.issuer_id}</code></li>
                    <li><span>Security</span><strong>{selected.security_name}</strong><code>{selected.security_id}</code></li>
                    <li><span>Listing</span><strong>{selected.symbol} on {selected.venue}</strong><code>{selected.listing_id}</code></li>
                  </ol>
                </section>
                <section>
                  <p className="eyebrow">What the feed says</p>
                  <h3>One selected observation</h3>
                  <dl>
                    <div><dt>Feed</dt><dd>{replay.source.name}</dd></div>
                    <div><dt>Coverage</dt><dd>{replay.source.coverage}</dd></div>
                    <div><dt>Source event</dt><dd>{formatUtcTime(currentPoint.source_event_time_utc ?? currentPoint.received_at_utc)}</dd></div>
                    <div><dt>Received</dt><dd>{formatUtcTime(currentPoint.received_at_utc)}</dd></div>
                  </dl>
                  <p className="plain-note">This is a labeled observation, not a claim that it is the complete market or objective truth.</p>
                </section>
              </div>
            )}
          </section>

          <p className="market-disclaimer">
            Spoofed prices are generated locally for UI and replay development; they are not exchange data. No recommendations, broker credentials, or trading actions are involved.
          </p>
        </>
      )}
    </main>
  );
}

function feedModeLabel(mode?: MarketDashboardSnapshot["mode"]): string {
  if (mode === "spoofed-live") return "Spoofed live feed";
  if (mode === "archive-replay") return "Stored replay";
  return mode === "fictional-preview" ? "Fictional preview" : "Preparing feed";
}

function formatQuote(value: number | null): string {
  return value === null ? "Not supplied" : `$${value.toFixed(2)}`;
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
      <svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Replay price movement and selected observation">
        <polyline className="market-chart-context" points={toPoints(coordinates)} fill="none" vectorEffect="non-scaling-stroke" />
        <polyline className="market-chart-active" points={toPoints(coordinates.slice(0, clampedIndex + 1))} fill="none" vectorEffect="non-scaling-stroke" />
        <line className="market-chart-playhead" x1={current.x} x2={current.x} y1="8" y2={height - 8} />
        <circle className="market-chart-point" cx={current.x} cy={current.y} r="6" />
      </svg>
    </div>
  );
}
