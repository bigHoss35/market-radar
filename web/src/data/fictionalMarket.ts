import type { MarketDashboardSnapshot } from "../types";

let sequence = 0;

const instruments = [
  {
    issuer_id: "issuer:ASTER",
    security_id: "security:ASTER-COMMON",
    listing_id: "listing:FICTIONAL-XYZF",
    symbol: "XYZF",
    company_name: "Aster Industries",
    security_name: "Fictional common stock",
    venue: "Fictional Exchange",
    base: 12.34,
    change: 1.48,
    state: "Evidence changed" as const
  },
  {
    issuer_id: "issuer:HELIO",
    security_id: "security:HELIO-COMMON",
    listing_id: "listing:FICTIONAL-HLOF",
    symbol: "HLOF",
    company_name: "Helio Systems",
    security_name: "Fictional common stock",
    venue: "Fictional Exchange",
    base: 38.72,
    change: -0.42,
    state: "Market observed" as const
  },
  {
    issuer_id: "issuer:NORTHSTAR",
    security_id: "security:NORTHSTAR-COMMON",
    listing_id: "listing:FICTIONAL-NSRF",
    symbol: "NSRF",
    company_name: "Northstar Fabrication",
    security_name: "Fictional common stock",
    venue: "Fictional Exchange",
    base: 7.91,
    change: 0.18,
    state: "Source disagreement" as const
  }
];

export function fictionalMarketSnapshot(): MarketDashboardSnapshot {
  sequence += 1;
  const now = new Date().toISOString();
  return {
    mode: "fictional-preview",
    generated_at_utc: now,
    sequence,
    instruments: instruments.map((instrument, instrumentIndex) => {
      const phase = sequence + instrumentIndex * 3;
      const movement = Math.sin(phase / 3) * instrument.base * 0.0007;
      const last = round(instrument.base + movement);
      const spread = Math.max(0.01, round(last * 0.0008));
      return {
        issuer_id: instrument.issuer_id,
        security_id: instrument.security_id,
        listing_id: instrument.listing_id,
        symbol: instrument.symbol,
        company_name: instrument.company_name,
        security_name: instrument.security_name,
        venue: instrument.venue,
        currency: "USD",
        last_price: last,
        bid_price: round(last - spread / 2),
        ask_price: round(last + spread / 2),
        change_percent: round(instrument.change + Math.sin(phase / 5) * 0.04),
        exchange_time_utc: now,
        received_at_utc: now,
        freshness_ms: 0,
        feed_name: "Fictional market stream",
        coverage_label: "Single fictional venue",
        market_state: "regular",
        semantic_state: instrument.state,
        sparkline: Array.from({ length: 24 }, (_, point) =>
          round(
            instrument.base +
              Math.sin((point + phase) / 3.2) * instrument.base * 0.002 +
              point * instrument.base * instrument.change * 0.00001
          )
        )
      };
    })
  };
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
