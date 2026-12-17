export type DisclosureLevel = "overview" | "evidence" | "fusion" | "audit";

export interface EvidenceItem {
  transition_id: string;
  asserted_state: string;
  event_id: string;
  observation_kind: string;
  source_url: string;
  first_seen_at_utc: string;
  receipt_ids: string[];
}

export interface ExplanationResponse {
  answer_type: "why-semantic-state";
  answer: string;
  subject_id: string;
  knowledge_time_utc: string;
  semantic_state: string;
  state_fingerprint?: string;
  evidence: EvidenceItem[];
  limitations: string[];
}

export interface FusionCandidate {
  event_id: string;
  kind: string;
  value: string;
  source_url: string;
  first_seen_at_utc: string;
  policy_priority: number;
}

export interface FusionProjection {
  projection_id: string;
  projection_type: "derived-best-available";
  subject_id: string;
  field: string;
  selected_value: string | null;
  selected_event_id: string | null;
  conflicting_values: boolean;
  unresolved: boolean;
  as_of_utc: string;
  policy_id: string;
  candidates: FusionCandidate[];
}

export interface FusionResponse {
  projection_type: "derived-field-fusion";
  projections: FusionProjection[];
}

export interface ManifestResponse {
  manifest_schema_version: string;
  manifest_id: string;
  environment: "fictional-demo";
  artifact_type: string;
  partition: {
    knowledge_date_utc: string;
    source_id: string;
  };
  record_count: number;
  fingerprints: Record<string, string>;
  quality_counts: {
    late: number;
    corrected: number;
    deleted: number;
    quarantined: number;
    duplicate_receipts: number;
  };
}

export interface ConfigDescriptor {
  fingerprint: string;
  version: string;
  text: string;
}

export interface ConfigAuditEntry {
  revision: number;
  kind: "fusion-policy" | "runtime" | "state-machine";
  prior_fingerprint: string;
  active_fingerprint: string;
  activated_at_utc: string;
  actor: string;
}

export interface RuntimeConfigResponse {
  editable: boolean;
  scope: "server-runtime" | "browser-preview";
  revision: number;
  max_workers: number;
  state_machine: ConfigDescriptor;
  fusion_policy: ConfigDescriptor;
  audit: ConfigAuditEntry[];
}

export interface ConfigValidationResponse {
  valid: boolean;
  kind: "fusion-policy" | "runtime" | "state-machine";
  candidate_fingerprint: string;
  affected_projection_count: number;
  affected_state_count: number;
  messages: string[];
}

export interface DemoBundle {
  mode: "live" | "snapshot";
  explanation: ExplanationResponse;
  fusion: FusionResponse;
  manifest: ManifestResponse;
  runtimeConfig: RuntimeConfigResponse;
}

export interface IntakeSummary {
  enabled: boolean;
  fictional_only: true;
  stored_receipts: number;
  quarantined_receipts: number;
  inbox_event_records: number;
  sealed_replay_events: number;
  recent: IntakeRecord[];
}

export interface IntakeRecord {
  status: "accepted" | "quarantined";
  receipt_id: string;
  received_at_utc: string;
  source_id: string;
  knowledge_partition: string;
  raw_sha256: string;
  event_count: number;
  semantic_duplicate_count: number;
}

export interface IntakeDraft {
  connector_id: string;
  source_id: string;
  source_url: string;
  observation_kind: "TradeObservation" | "FilingObservation" | "BroadcastObservation";
  subject_id: string;
  measure: string;
  value: string;
}

export interface IntakeResult {
  status: "accepted" | "quarantined";
  fictional: true;
  receipt: {
    receipt_id: string;
    received_at_utc: string;
    raw_sha256: string;
  };
  storage: {
    knowledge_partition: string;
    raw_uri: string;
    raw_sha256: string;
    byte_length: number;
  };
  quality: {
    report_id: string;
    conforms: boolean;
    checks: Array<{ control_id: string; status: "pass" | "fail"; message: string }>;
  };
  semantics: {
    conforms: boolean;
    report_count: number;
    event_ids: string[];
  };
  deduplication: {
    semantic_duplicate_count: number;
    new_semantic_event_count: number;
  };
  sealed_replay_updated: false;
  message: string;
}

export interface IngestionHealth {
  enabled: boolean;
  effective_enabled: boolean;
  fictional_only: true;
  state: "ready" | "starting" | "running" | "caught-up" | "degraded";
  source: {
    connector_id: string;
    source_id: string;
    source_url: string;
    poll_interval_ms: number;
    max_batch_records: number;
  };
  cursor: {
    committed: number;
    available: number;
    lag: number;
  };
  activity: {
    cycles: number;
    accepted_changes: number;
    duplicate_changes: number;
    gap_errors: number;
    error_count: number;
    last_checkpoint_id: string | null;
    last_receipt_id: string | null;
    last_success_at_utc: string | null;
    last_error: string | null;
  };
  storage: {
    format: string;
    compression: string;
    partition_clock: "server-received-utc";
    hot: { role: string; objects: number; retention_days: number };
    warm: { role: string; objects: number; retention_days: number };
    cold: { role: string; objects: number; after_days: number };
    checkpoint_history: number;
    replay_packs: number;
  };
  configuration_fingerprint: string;
}

export interface MarketDashboardInstrument {
  issuer_id: string;
  security_id: string;
  listing_id: string;
  symbol: string;
  company_name: string;
  security_name: string;
  venue: string;
  currency: "USD";
  last_price: number;
  bid_price: number | null;
  ask_price: number | null;
  change_percent: number;
  change_basis?: "archive-window";
  exchange_time_utc: string | null;
  received_at_utc: string;
  freshness_ms: number | null;
  feed_name: string;
  coverage_label: string;
  market_state: "regular" | "closed" | "halted" | "unknown";
  semantic_state: string;
  sparkline: number[];
}

export interface MarketDashboardSnapshot {
  mode: "spoofed-live" | "archive-replay" | "fictional-preview";
  fictional: true;
  generated_at_utc: string;
  sequence: number;
  instruments: MarketDashboardInstrument[];
}

export interface MarketReplayPoint {
  knowledge_time_utc: string;
  source_event_time_utc: string | null;
  received_at_utc: string;
  sequence: number;
  price: number;
  event_id: string;
  receipt_id: string;
  source_url: string;
}

export interface MarketReplayResponse {
  mode: "archive-replay" | "fictional-preview";
  fictional: true;
  subject_id: string;
  symbol: string;
  company_name: string;
  security_name: string;
  venue: string;
  available_start_utc: string;
  available_end_utc: string;
  source: {
    name: string;
    coverage: string;
    external: false;
  };
  storage: {
    tier: "warm" | "browser-preview";
    format: string;
    compression: string;
    compressed_bytes: number;
    uncompressed_bytes: number;
    saved_bytes: number;
    content_fingerprint: string;
  };
  projection: {
    total_points: number;
    returned_points: number;
    downsampled: boolean;
  };
  points: MarketReplayPoint[];
}
