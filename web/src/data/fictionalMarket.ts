import type {
  MarketDashboardSnapshot,
  MarketReplayResponse,
  MlLabReport,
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

export function fictionalMlLab(): MlLabReport {
  const metrics = {
    row_count: 70,
    mean_absolute_error_basis_points: 7.326507832,
    root_mean_squared_error_basis_points: 11.820960547,
    mean_error_basis_points: -0.66347587,
    directional_accuracy_percent: 85.714285714
  };
  const fingerprint = `sha256:${"3".repeat(64)}`;
  return {
    schema_version: "ml-lab-report-v1",
    fictional: true,
    generated_from_data_at_utc: "2026-12-16T16:05:00.201000Z",
    orders_permitted: false,
    recommendation: false,
    prediction_count: 70,
    report_fingerprint: fingerprint,
    summary: {
      feature_row_count: 344,
      holdout_row_count: 70,
      horizon_steps: 3,
      model_scope: "pooled",
      security_count: 4,
      selected_ridge_lambda: 100,
      status: "experimental-challenger",
      target: "future_mid_return_basis_points"
    },
    dataset_manifest: {
      feature_names: [
        "return_1_basis_points",
        "return_3_basis_points",
        "moving_mean_gap_basis_points",
        "mean_absolute_move_basis_points",
        "spread_basis_points",
        "volume_gap_basis_points",
        "semantic_state_code"
      ],
      point_in_time_safe: true,
      future_labels_separate: true,
      split: {
        method: "chronological-purged",
        random_shuffle: false,
        train_rows: 194,
        validation_rows: 56,
        holdout_rows: 70,
        train_purged_rows: 12,
        validation_purged_rows: 12
      },
      leakage_checks: [
        "chronological-split",
        "label-maturity-purge",
        "train-only-fold-normalization",
        "sealed-holdout-not-used-for-tuning",
        "random-shuffle-disabled"
      ].map((control) => ({ control, status: "pass" as const })),
      lineage: {
        code_fingerprint: fingerprint,
        configuration_fingerprint: fingerprint,
        dataset_rows_fingerprint: fingerprint,
        input_fingerprint: fingerprint
      },
      dataset_manifest_fingerprint: fingerprint
    },
    model_card: {
      name: "Pooled fictional intraday ridge baseline",
      status: "experimental-challenger",
      algorithm: "ridge-linear-regression",
      model_scope: "pooled",
      prediction_to_action_permitted: false,
      broker_routing_permitted: false,
      limitations: [
        "All inputs and results are fictional and do not establish market performance.",
        "The teaching tape is small, synthetic, and does not represent market microstructure.",
        "Direction accuracy and error metrics are diagnostics, not evidence of profitability.",
        "No prediction is converted into a decision or action."
      ],
      evaluation: {
        holdout: metrics,
        validation: { ...metrics, row_count: 56, mean_absolute_error_basis_points: 6.241681727 },
        zero_change_holdout_baseline: {
          ...metrics,
          mean_absolute_error_basis_points: 11.576442632,
          directional_accuracy_percent: 0
        }
      },
      autotune: {
        method: "bounded-grid-search-with-expanding-walk-forward-validation",
        metric: "walk_forward_mean_absolute_error_basis_points",
        selected_ridge_lambda: 100,
        walk_forward_folds: 3,
        worker_cap: 4,
        candidate_cap: 8,
        automatic_promotion_permitted: false,
        candidates: [0, 0.1, 1, 10, 100].map((ridge_lambda, index) => ({
          ridge_lambda,
          walk_forward_mean_absolute_error_basis_points: 7.21 - index * 0.2
        }))
      },
      security_specific_model_gate: {
        enabled: false,
        minimum_mature_rows: 20_000,
        required_walk_forward_improvement_basis_points: 1,
        requires_data_quality_pass: true,
        requires_drift_pass: true,
        requires_human_review: true
      },
      lineage: {
        code_fingerprint: fingerprint,
        configuration_fingerprint: fingerprint,
        dataset_manifest_fingerprint: fingerprint,
        model_fingerprint: fingerprint
      }
    },
    sample_predictions: [
      {
        as_of_knowledge_time_utc: "2026-12-16T15:45:00.194000Z",
        label_matured_at_utc: "2026-12-16T15:48:00.194000Z",
        listing_id: "listing:FICTIONAL-HBRF",
        predicted_return_basis_points: 3.963563628,
        observed_future_return_basis_points: 2.728910073,
        prediction_id: fingerprint,
        feature_row_id: fingerprint,
        model_fingerprint: fingerprint,
        status: "experimental-unverified-derived-claim",
        prediction_to_action_permitted: false
      }
    ]
  };
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
