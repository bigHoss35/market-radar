import { useEffect, useMemo, useState } from "react";
import { loadMarketDashboard } from "../api";
import { formatFriendlyTime, formatUtcTime } from "../format";
import type { DemoBundle, MarketDashboardSnapshot } from "../types";

export function MarketDashboard({
  mode,
  onOpenReplay
}: {
  mode: DemoBundle["mode"];
  onOpenReplay: () => void;
}) {
  const [snapshot, setSnapshot] = useState<MarketDashboardSnapshot | null>(null);
  const [selectedSymbol, setSelectedSymbol] = useState("XYZF");
  const [detailsOpen, setDetailsOpen] = useState(false);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      const next = await loadMarketDashboard(mode);
      if (active) setSnapshot(next);
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 1_500);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [mode]);

  const selected = useMemo(
    () =>
      snapshot?.instruments.find((instrument) => instrument.symbol === selectedSymbol) ??
      snapshot?.instruments[0],
    [selectedSymbol, snapshot]
  );

  return (
    <main id="main-content" className="market-dashboard">
      <section className="market-intro" aria-labelledby="market-title">
        <div>
          <p className="eyebrow">Observe first</p>
          <h1 id="market-title">Market now</h1>
          <p>Choose a stock. Open more only when you want to know why.</p>
        </div>
        <div className="stream-status" aria-live="polite">
          <span className="live-dot" aria-hidden="true" />
          <div>
            <strong>{snapshot?.mode === "connected" ? "Connected feed" : "Fictional demo stream"}</strong>
            <small>{snapshot ? `Update ${snapshot.sequence}` : "Connecting…"}</small>
          </div>
        </div>
      </section>

      {!snapshot || !selected ? (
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
                <strong>${selected.last_price.toFixed(2)}</strong>
                <span className={selected.change_percent >= 0 ? "price-up" : "price-down"}>
                  {selected.change_percent >= 0 ? "+" : ""}{selected.change_percent.toFixed(2)}% today
                </span>
              </div>
            </header>

            <Sparkline values={selected.sparkline} positive={selected.change_percent >= 0} />

            <div className="quote-row">
              <div><span>Bid</span><strong>${selected.bid_price.toFixed(2)}</strong></div>
              <div><span>Ask</span><strong>${selected.ask_price.toFixed(2)}</strong></div>
              <div><span>State</span><strong>{selected.semantic_state}</strong></div>
              <div><span>Updated</span><strong>{formatFriendlyTime(selected.received_at_utc)}</strong></div>
            </div>

            <div className="market-actions">
              <button className="button button-primary" type="button" onClick={() => setDetailsOpen((open) => !open)}>
                {detailsOpen ? "Show less" : "Explore this stock"}
              </button>
              <button className="button button-quiet" type="button" onClick={onOpenReplay}>
                Rewind the morning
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
                  <h3>One current observation</h3>
                  <dl>
                    <div><dt>Feed</dt><dd>{selected.feed_name}</dd></div>
                    <div><dt>Coverage</dt><dd>{selected.coverage_label}</dd></div>
                    <div><dt>Exchange time</dt><dd>{formatUtcTime(selected.exchange_time_utc)}</dd></div>
                    <div><dt>Received</dt><dd>{formatUtcTime(selected.received_at_utc)}</dd></div>
                  </dl>
                  <p className="plain-note">This is an observation from a labeled feed, not a claim that this is the complete market or objective truth.</p>
                </section>
              </div>
            )}
          </section>

          <p className="market-disclaimer">
            Fictional prices for UI validation. No recommendations or trading actions. A connected deployment will show feed coverage, entitlement, and freshness just as explicitly.
          </p>
        </>
      )}
    </main>
  );
}

function Sparkline({ values, positive }: { values: number[]; positive: boolean }) {
  const width = 900;
  const height = 230;
  const minimum = Math.min(...values);
  const maximum = Math.max(...values);
  const range = maximum - minimum || 1;
  const points = values
    .map((value, index) => {
      const x = (index / Math.max(1, values.length - 1)) * width;
      const y = height - 18 - ((value - minimum) / range) * (height - 36);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
  return (
    <div className={`market-chart ${positive ? "is-positive" : "is-negative"}`} aria-label="Recent fictional price path">
      <svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Recent price movement">
        <polyline points={points} fill="none" vectorEffect="non-scaling-stroke" />
      </svg>
    </div>
  );
}
