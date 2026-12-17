import type {
  MarketDashboardSnapshot,
  MarketReplayResponse,
  PaperLabResponse
} from "../types";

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
    sector: "Industrials",
    industry: "Automation equipment",
    base: 12.34,
    change: 1.48,
    state: "Evidence changed" as const
  }
];

export function fictionalMarketSnapshot(): MarketDashboardSnapshot {
  sequence += 1;
  const now = new Date().toISOString();
  return {
    mode: "fictional-preview",
    fictional: true,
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
        sector: instrument.sector,
        industry: instrument.industry,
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
        session_state: "Opening hour",
        semantic_state: instrument.state,
        state_policy_fingerprint: "browser-preview-policy",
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

export function fictionalMarketReplay(): MarketReplayResponse {
  const end = Date.now();
  const points = Array.from({ length: 48 }, (_, index) => {
    const timestamp = new Date(end - (47 - index) * 4_000).toISOString();
    const price = round(12.34 + Math.sin(index / 3.2) * 0.08 + index * 0.003);
    return {
      knowledge_time_utc: timestamp,
      source_event_time_utc: timestamp,
      received_at_utc: timestamp,
      sequence: index + 1,
      price,
      bid_price: round(price - 0.01),
      ask_price: round(price + 0.01),
      volume: 100_000 + index * 137,
      market_status: "regular" as const,
      session_state: "Opening hour",
      semantic_state: index > 30 ? "Rising trend" : "Range-bound",
      conditions: [],
      transition: {
        status: index === 0 ? "initial" as const : index === 31 ? "valid" as const : "self" as const,
        previous_state: index === 0 ? null : index === 31 ? "Range-bound" : index > 31 ? "Rising trend" : "Range-bound",
        candidate_state: index > 30 ? "Rising trend" : "Range-bound"
      },
      state_reason: "Browser preview state derived from the local fictional series.",
      metrics: {
        trend_basis_points: 0,
        volatility_basis_points: 0,
        spread_basis_points: 8
      },
      state_lineage: {
        policy_fingerprint: "browser-preview-policy",
        evidence_event_ids: [`fictional-preview-event-${index + 1}`]
      },
      event_id: `fictional-preview-event-${index + 1}`,
      receipt_id: `fictional-preview-receipt-${index + 1}`,
      source_url: "https://stream.example.invalid/v1/trades"
    };
  });
  return {
    mode: "fictional-preview",
    fictional: true,
    subject_id: "issuer:ASTER",
    symbol: "XYZF",
    company_name: "Aster Industries",
    security_name: "Fictional common stock",
    venue: "Fictional Exchange",
    sector: "Industrials",
    industry: "Automation equipment",
    available_start_utc: points.at(0)?.knowledge_time_utc ?? new Date(end).toISOString(),
    available_end_utc: points.at(-1)?.knowledge_time_utc ?? new Date(end).toISOString(),
    source: {
      name: "Spoofed live feed",
      coverage: "Local fictional session; not exchange data",
      external: false
    },
    storage: {
      tier: "browser-preview",
      format: "preview-series-v1",
      compression: "none",
      compressed_bytes: 0,
      uncompressed_bytes: 0,
      saved_bytes: 0,
      content_fingerprint: "browser-preview"
    },
    projection: {
      total_points: points.length,
      returned_points: points.length,
      downsampled: false
    },
    points
  };
}

export function fictionalPaperLab(): PaperLabResponse {
  return {
    mode: "simulation-only",
    fictional: true,
    broker_routing: false,
    recommendation: false,
    account_currency: "USD",
    starting_cash_micros: 100_000_000_000,
    ending_cash_micros: 100_000_000_000,
    ending_net_liquidation_micros: 100_000_000_000,
    net_profit_loss_micros: 0,
    return_basis_points: 0,
    maximum_drawdown_basis_points: 0,
    accepted_actions: 0,
    rejected_actions: 0,
    fill_count: 0,
    algorithms: [
      { id: "momentum", objective: "participate in a sustained move", role: "proposal" },
      { id: "mean-reversion", objective: "inspect deviations from a rolling mean", role: "proposal" },
      { id: "volatility-avoidance", objective: "veto entries above a movement cap", role: "guardrail" },
      { id: "do-nothing", objective: "zero-action comparison", role: "baseline" }
    ],
    actions: [],
    ending_positions: {},
    end_of_day: {
      summary: "The browser preview has not run a persisted simulation.",
      limitations: ["Fictional preview only; no broker connection exists."]
    },
    lineage: {
      strategy_fingerprint: "browser-preview",
      policy_fingerprint: "browser-preview",
      report_fingerprint: "browser-preview",
      event_tape_fingerprint: "browser-preview",
      code_fingerprint: "browser-preview",
      configuration_fingerprint: "browser-preview"
    }
  };
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
