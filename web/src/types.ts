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

export type ConfigKind =
  | "fusion-policy"
  | "runtime"
  | "state-machine"
  | "market-states"
  | "strategy-lab"
  | "paper-simulation"
  | "ingestion";

export interface ConfigDocument {
  kind: ConfigKind;
  revision: number;
  fingerprint: string;
  parent_fingerprint: string | null;
  activated_at_utc: string;
  actor: string;
  reload_class: "hot" | "drain-restart";
  text: string;
}

export interface ConfigAuditEntry {
  revision: number;
  kind: ConfigKind;
  prior_fingerprint: string;
  active_fingerprint: string;
  activated_at_utc: string;
  actor: string;
  reload_class?: "hot" | "drain-restart";
}

export interface RuntimeConfigResponse {
  editable: boolean;
  scope: "server-runtime" | "browser-preview";
  revision: number;
  max_workers: number;
  state_machine: ConfigDescriptor;
  fusion_policy: ConfigDescriptor;
  pending_restart: boolean;
  documents: ConfigDocument[];
  audit: ConfigAuditEntry[];
}

export interface ConfigValidationResponse {
  valid: boolean;
  kind: ConfigKind;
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
    caught_up_poll_interval_ms: number;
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
  sector: string;
  industry: string;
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
  session_state: string;
  semantic_state: string;
  state_policy_fingerprint: string;
  sparkline: number[];
}

export interface MarketDashboardSnapshot {
  mode: "spoofed-live" | "archive-replay" | "fictional-preview";
  fictional: true;
  generated_at_utc: string;
  sequence: number;
  instruments: MarketDashboardInstrument[];
}

export interface SecurityMasterEntry {
  claim_id: string;
  issuer_id: string;
  security_id: string;
  listing_id: string;
  symbol_assignment_id: string;
  cik: string | null;
  company_name: string;
  symbol: string;
  exchange: string;
  asset_id: string | null;
  asset_class: string | null;
  asset_status: string | null;
  tradable: boolean | null;
  provider_id: string;
  source_claim_count: number;
  providers: string[];
  conflict_count: number;
  truth_status: "unverified-provider-claim" | "policy-projected-provider-claims";
  provider_record_id: string;
}

export interface SecurityMasterSnapshot {
  mode: "fictional-seed" | "external-provider-claims" | "multi-source-projection";
  fictional: boolean;
  snapshot_id: string;
  provider_id: string;
  source_url: string;
  source_published_at_utc: null;
  received_at_utc: string;
  computed_at_utc: string;
  raw_artifact_id: string;
  receipt_id: string;
  truth_status:
    | "provider-claims-not-canonical-truth"
    | "policy-projected-provider-claims-not-canonical-truth";
  sources?: Array<{
    provider_id: string;
    source_url: string;
    snapshot_id: string;
    received_at_utc: string;
    entry_count: number;
  }>;
  counts: {
    entries: number;
    raw_claims?: number;
    providers?: number;
    historical_snapshots?: number;
    issuers: number;
    exchanges: number;
    semantic_duplicates: number;
    returned: number;
  };
  entries: SecurityMasterEntry[];
}

export type IdentityResolutionStatus =
  | "resolved-provisional"
  | "ambiguous"
  | "unresolved"
  | "not-known-at-cutoff";

export interface IdentityResolutionCandidate {
  claim_id: string;
  company_id: string;
  security_id: string;
  listing_id: string;
  symbol_assignment_id: string;
  company_name: string;
  symbol: string;
  venue: string;
  cik: string | null;
  asset_id: string | null;
  asset_class: string | null;
  asset_status: string | null;
  tradable: boolean | null;
  provider_id: string;
  snapshot_id: string;
  provider_record_id: string;
  source_url: string;
  receipt_id: string;
  assignment_known_from_utc: string;
  assignment_known_to_utc: null;
  valid_time_basis: "first-observed-by-market-radar-not-source-effective-time";
}

export interface IdentityFieldEvidence {
  provider_id: string;
  value: string;
  claim_id: string;
  receipt_id: string;
  snapshot_id: string;
  known_from_utc: string;
}

export interface IdentityFieldDecision {
  field: "company_name" | "security_type" | "venue" | "symbol" | "status" | "tradable";
  selected_value: string | null;
  selected_provider: string | null;
  agreement: "agreed" | "single-source" | "conflict" | "unknown";
  evidence: IdentityFieldEvidence[];
}

export interface IdentityFieldProjection {
  agreement_count: number;
  conflict_count: number;
  single_source_count: number;
  providers: string[];
  fields: IdentityFieldDecision[];
}

export interface IdentityResolution {
  schema_version: "identity-resolution-v2";
  resolution_id: string;
  status: IdentityResolutionStatus;
  provisional: true;
  observed_symbol: string;
  provider_subject_id: string;
  knowledge_at_utc: string;
  snapshot_id: string;
  snapshot_received_at_utc: string;
  provider_id: string;
  policy: {
    version: string;
    fingerprint: string;
    provider_priority: string[];
    company_name_provider_priority: string[];
    security_type_provider_priority: string[];
    venue_provider_priority: string[];
    symbol_provider_priority: string[];
    status_provider_priority: string[];
    tradable_provider_priority: string[];
    symbol_match: "exact-case-sensitive";
    identity_join: "exact-symbol-and-normalized-venue";
    knowledge_time_rule: "snapshot-received-at-or-before-cutoff";
    conflict_action: "retain-all-claims-and-project-by-policy";
    ambiguity_action: "retain-provider-subject";
    unmatched_action: "retain-provider-subject";
    max_candidates: number;
  };
  selected: IdentityResolutionCandidate | null;
  candidate_count: number;
  identity_cluster_count: number;
  snapshots_considered: number;
  candidates: IdentityResolutionCandidate[];
  field_projection: IdentityFieldProjection | null;
  rationale: string;
  uncertainties: string[];
  truth_status: "policy-projected-best-available-claim";
  observation_subject_rewritten: false;
  orders_permitted: false;
}

export interface ConnectorStatus {
  market_data: {
    provider_id: "alpaca-market-data";
    enabled: boolean;
    deployment_enabled: boolean;
    local_start_permitted: boolean;
    credentials_configured: boolean;
    credential_store: "macos-keychain";
    feed: "sip" | "iex" | "delayed_sip" | "test";
    transport_state:
      | "disabled"
      | "credential-needed"
      | "ready"
      | "configured-not-started"
      | "running";
    channels: Array<"trade" | "quote" | "trading-status">;
    orders_permitted: false;
  };
  security_master: {
    provider_id: "market-radar-multi-source-projection";
    enabled: boolean;
    source_url: string;
    refresh_interval_hours: number;
    providers: string[];
    alpaca_enabled: boolean;
    automatic_refresh_enabled: boolean;
    alpaca_source_url: string;
    alpaca_refresh_interval_hours: number;
    alpaca_refresh_state:
      | "waiting-for-credentials"
      | "refreshing"
      | "scheduled"
      | "retry-scheduled";
    last_alpaca_refresh_at_utc: string | null;
    last_alpaca_error: string | null;
    orders_permitted: false;
  };
}

export interface LiveMarketObservation {
  observation_id: string;
  provider_id: "alpaca-market-data";
  feed: "sip" | "iex" | "delayed_sip" | "test";
  kind: "trade" | "quote" | "trading-status";
  symbol: string;
  provider_timestamp_raw: string;
  provider_timestamp_utc: string;
  received_at_utc: string;
  provider_message_id: string;
  price_micros: number | null;
  bid_price_micros: number | null;
  ask_price_micros: number | null;
  size: number | null;
  bid_size: number | null;
  ask_size: number | null;
  status_code: string | null;
  raw_frame_sha256: string;
  truth_status: "external-source-observation";
}

export interface LiveMarketHealth {
  provider_id: "alpaca-market-data";
  state:
    | "idle"
    | "connecting"
    | "running"
    | "reconnecting"
    | "stopping"
    | "stopped"
    | "degraded";
  running: boolean;
  credentials_configured: boolean;
  credential_store: "macos-keychain";
  feed: "sip" | "iex" | "delayed_sip" | "test" | null;
  symbols: string[];
  configuration_fingerprint: string | null;
  gap_backfill_config: {
    enabled: boolean;
    page_limit: number;
    max_pages_per_kind: number;
    max_symbols: number;
  } | null;
  started_at_utc: string | null;
  connection_attempts: number;
  reconnects: number;
  gap_markers: number;
  gap_backfill_attempts: number;
  gap_backfill_succeeded: number;
  gap_backfill_failed: number;
  gap_backfill_pages: number;
  gap_backfill_observations: number;
  gap_backfill_events: number;
  replay_publications: number;
  sealed_replay_events: number;
  frames_received: number;
  observations_received: number;
  semantic_duplicates: number;
  canonical_events_written: number;
  quarantined_frames: number;
  dedupe_window_resets: number;
  last_receipt_id: string | null;
  last_provider_at_utc: string | null;
  last_received_at_utc: string | null;
  last_gap_id: string | null;
  last_gap_status: string | null;
  last_gap_reconciled_at_utc: string | null;
  last_replay_fingerprint: string | null;
  last_replay_published_at_utc: string | null;
  last_error: string | null;
  orders_permitted: false;
  truth_status: "external-source-observations-not-canonical-truth";
  recent: LiveMarketObservation[];
}

export interface MarketSessionWindow {
  session_date: string;
  opens_at_utc: string;
  closes_at_utc: string;
  early_close: boolean;
}

export interface IdentityReadiness {
  state:
    | "ready"
    | "waiting-for-identity"
    | "stale-identity"
    | "missing-symbol-identity"
    | "future-identity-snapshot"
    | "disabled";
  ready: boolean;
  reason: string;
  provider_id: "alpaca-paper-assets";
  snapshot_id: string | null;
  snapshot_received_at_utc: string | null;
  receipt_id: string | null;
  raw_artifact_id: string | null;
  missing_symbols: string[];
  age_seconds: number | null;
  maximum_age_hours: number;
  last_refresh_error: string | null;
}

export interface MarketSessionRecorderHealth {
  schema_version: "market-session-recorder-v1";
  enabled: boolean;
  editable: boolean;
  scheduler_running: boolean;
  state:
    | "not-started"
    | "disabled"
    | "closed-day"
    | "waiting-for-open"
    | "waiting-for-identity"
    | "starting"
    | "recording"
    | "observer-in-use"
    | "stopping"
    | "sealing"
    | "session-ended"
    | "session-complete"
    | "calendar-coverage-required"
    | "degraded";
  credentials_configured: boolean;
  feed: "iex" | "sip" | "delayed_sip";
  symbols: string[];
  timezone: "America/New_York";
  calendar_source_url: string;
  calendar_valid_from: string;
  calendar_valid_through: string;
  configuration_fingerprint: string;
  configuration_text: string;
  timestamp_resolution: "microsecond";
  evaluated_at_utc: string | null;
  current_window: MarketSessionWindow | null;
  next_window: MarketSessionWindow | null;
  owned_session_date: string | null;
  last_action_at_utc: string | null;
  last_summary_fingerprint: string | null;
  last_summary_at_utc: string | null;
  last_replay_fingerprint: string | null;
  last_error: string | null;
  identity_readiness: IdentityReadiness;
  orders_permitted: false;
}

export interface DailyIngestionCoordinatorHealth {
  schema_version: "daily-ingestion-coordinator-v1";
  enabled: boolean;
  editable: boolean;
  scheduler_running: boolean;
  state:
    | IdentityReadiness["state"]
    | "ready-for-session"
    | "materializing"
    | "materialization-retry";
  evaluated_at_utc: string;
  timestamp_resolution: "microsecond";
  configuration_fingerprint: string;
  identity: IdentityReadiness;
  session: {
    last_session_date: string | null;
    last_summary_fingerprint: string | null;
    last_replay_fingerprint: string | null;
    materialization_state:
      | "waiting-for-session"
      | "awaiting-materialization"
      | "materialized"
      | "no-observations"
      | "retry-scheduled";
    last_materialization_id: string | null;
    last_materialized_at_utc: string | null;
    feature_rows: number;
    matured_labels: number;
    last_error: string | null;
  };
  controls: {
    identity_before_observation: true;
    automatic_sealing: true;
    automatic_materialization: true;
    automatic_model_training_permitted: false;
    prediction_to_action_permitted: false;
    broker_routing_permitted: false;
    orders_permitted: false;
  };
}

export interface SessionOperationsCheck {
  control_id: string;
  label: string;
  status: "pass" | "pending" | "fail";
  critical: boolean;
  observation: string;
}

export interface SessionPreflightAudit {
  schema_version: "session-preflight-audit-v1";
  evaluated_at_utc: string;
  timestamp_resolution: "microsecond";
  state: "blocked" | "ready-with-pending-stream-proof" | "ready";
  checks: SessionOperationsCheck[];
  configuration_fingerprints: {
    session_operations: string;
    market_recorder: string;
    daily_ingestion: string;
  };
  identity_snapshot_id: string | null;
  identity_snapshot_received_at_utc: string | null;
  observed_counts: {
    frames: number;
    observations: number;
    gaps: number;
    failed_recoveries: number;
    quarantined: number;
  };
  automatic_model_training_permitted: false;
  prediction_to_action_permitted: false;
  broker_routing_permitted: false;
  orders_permitted: false;
}

export interface SessionOperationsStatus {
  schema_version: "session-operations-v1";
  evaluated_at_utc: string;
  timestamp_resolution: "microsecond";
  state: "blocked" | "ready-with-pending-stream-proof" | "ready";
  preflight_persisted: boolean;
  checks: SessionOperationsCheck[];
  storage: {
    hot_objects: number;
    warm_objects: number;
    cold_objects: number;
    checkpoint_history: number;
    replay_packs: number;
  };
  rehearsal: {
    feed: "test";
    symbol: "FAKEPACA";
    timeout_seconds: number;
    poll_milliseconds: number;
    proves: string;
    does_not_prove: string;
  };
  policy: {
    configuration_fingerprint: string;
    preflight_max_age_minutes: number;
    maximum_unresolved_gaps: 0;
    maximum_quarantined_frames: 0;
  };
  recorder: MarketSessionRecorderHealth;
  live_market: LiveMarketHealth;
  daily_ingestion: DailyIngestionCoordinatorHealth;
  audit_reference: { fingerprint: string; path: string } | null;
  last_preflight: SessionPreflightAudit | null;
  controls: {
    automatic_model_training_permitted: false;
    prediction_to_action_permitted: false;
    broker_routing_permitted: false;
    orders_permitted: false;
  };
}

export interface ExternalReplayPublication {
  publication_fingerprint: string;
  published_at_utc: string;
  event_count: number;
  symbol_count: number;
  partition_count: number;
  provider_id: "alpaca-market-data";
  truth_status: "sealed-external-source-observations-not-canonical-truth";
  orders_permitted: false;
}

export interface ExternalMarketReplayPoint {
  event_time_utc: string;
  knowledge_time_utc: string;
  received_at_utc: string;
  sequence: number;
  last_price: number | null;
  bid_price: number | null;
  ask_price: number | null;
  trade_size: number | null;
  bid_size: number | null;
  ask_size: number | null;
  market_status: string | null;
  source_url: string;
  receipt_id: string;
  event_ids: string[];
  semantic_state: "unclassified-source-observation";
  truth_status: "external-source-observation";
}

export interface ExternalMarketReplay {
  mode: "sealed-external-replay";
  fictional: false;
  provider_id: "alpaca-market-data";
  symbol: string;
  subject_id: string;
  total_points: number;
  points: ExternalMarketReplayPoint[];
  storage: {
    compression: "mrlzss-v1";
    compressed_bytes: number;
    uncompressed_bytes: number;
    content_fingerprint: string;
  };
  truth_status: "sealed-external-source-observations-not-canonical-truth";
  orders_permitted: false;
}

export interface MarketReplayPoint {
  knowledge_time_utc: string;
  source_event_time_utc: string | null;
  received_at_utc: string;
  sequence: number;
  price: number;
  bid_price: number | null;
  ask_price: number | null;
  volume: number | null;
  market_status: "regular" | "halted" | "unknown";
  session_state: string;
  semantic_state: string;
  conditions: string[];
  transition: {
    status: "initial" | "self" | "valid" | "rejected";
    previous_state: string | null;
    candidate_state: string;
  };
  state_reason: string;
  metrics: {
    trend_basis_points: number;
    volatility_basis_points: number;
    spread_basis_points: number | null;
  };
  state_lineage: {
    policy_fingerprint: string;
    evidence_event_ids: string[];
  };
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
  sector: string;
  industry: string;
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

export interface PaperLabAction {
  action_id: string;
  known_at_utc: string;
  listing_id: string;
  side: "buy" | "sell";
  quantity: number;
  strategy_id: string;
  rationale: string;
  source_event_id: string;
  accepted: boolean;
  decision_reason: string;
  fill: null | {
    fill_id: string;
    price_micros: number;
    notional_micros: number;
    transaction_cost_micros: number;
  };
}

export interface PaperLabResponse {
  mode: "simulation-only";
  fictional: true;
  broker_routing: false;
  recommendation: false;
  account_currency: "USD";
  starting_cash_micros: number;
  ending_cash_micros: number;
  ending_net_liquidation_micros: number;
  net_profit_loss_micros: number;
  return_basis_points: number;
  maximum_drawdown_basis_points: number;
  accepted_actions: number;
  rejected_actions: number;
  fill_count: number;
  algorithms: Array<{
    id: string;
    objective: string;
    role: "proposal" | "guardrail" | "baseline";
  }>;
  actions: PaperLabAction[];
  ending_positions: Record<string, number>;
  end_of_day: { summary: string; limitations: string[] };
  lineage: {
    strategy_fingerprint: string;
    policy_fingerprint: string;
    report_fingerprint: string;
    event_tape_fingerprint: string;
    code_fingerprint: string;
    configuration_fingerprint: string;
  };
}

export interface MlMetrics {
  row_count: number;
  mean_absolute_error_basis_points: number;
  root_mean_squared_error_basis_points: number;
  mean_error_basis_points: number;
  directional_accuracy_percent: number;
}

export interface MlDataFactoryStatus {
  schema_version: "ml-data-factory-status-v1";
  editable: boolean;
  status:
    | "waiting-for-sealed-replay"
    | "quality-or-identity-review-required"
    | "collecting"
    | "training-data-ready";
  reason: string;
  counts: {
    replay_packs: number;
    input_events: number;
    unique_events: number;
    symbols: number;
    reconstructed_points: number;
    complete_points: number;
    incomplete_points: number;
    crossed_or_wide_points: number;
    resolved_points: number;
    ambiguous_points: number;
    unresolved_points: number;
    not_known_at_cutoff_points: number;
    eligible_listings: number;
    feature_rows: number;
    matured_labels: number;
    pending_labels: number;
  };
  time_range: {
    knowledge_start_utc: string | null;
    knowledge_end_utc: string | null;
  };
  lineage: {
    input_fingerprint: string;
    configuration_fingerprint: string;
    identity_policy_fingerprint: string;
  };
  storage: {
    source: "sealed-external-replay";
    partitioning: string[];
    compression: "mrlzss-v1";
    redistribution_scope: "private-local-only";
  };
  automatic_model_training_permitted: false;
  prediction_to_action_permitted: false;
  broker_routing_permitted: false;
  orders_permitted: false;
}

export interface MlDataMaterialization {
  schema_version: "ml-data-materialization-v1";
  materialization_id: string;
  status: MlDataFactoryStatus["status"];
  fictional: false;
  provider_id: "alpaca-market-data";
  feature_set_version: string;
  label_definition_version: string;
  generated_from_data_at_utc: string | null;
  counts: {
    source_packs: number;
    source_events: number;
    resolved_points: number;
    eligible_listings: number;
    feature_rows: number;
    matured_labels: number;
    pending_labels: number;
  };
  quality: {
    status: "pass" | "review-required";
    reason: string;
    incomplete_points: number;
    crossed_or_wide_points: number;
    ambiguous_points: number;
    unresolved_points: number;
    not_known_at_cutoff_points: number;
  };
  lineage: {
    source_pack_fingerprints: string[];
    input_fingerprint: string;
    dataset_fingerprint: string;
    configuration_fingerprint: string;
    identity_policy_fingerprint: string;
  };
  storage: {
    compression: "mrlzss-v1";
    redistribution_scope: "private-local-only";
    feature_artifacts: Array<{ path: string; record_count: number }>;
    label_artifacts: Array<{ path: string; record_count: number }>;
  };
  controls: {
    sealed_replay_only: true;
    knowledge_time_identity_resolution: true;
    future_labels_physically_separate: true;
    automatic_model_training_permitted: false;
    prediction_to_action_permitted: false;
    broker_routing_permitted: false;
    orders_permitted: false;
  };
}

export interface MlLabReport {
  schema_version: "ml-lab-report-v1";
  fictional: true;
  generated_from_data_at_utc: string;
  orders_permitted: false;
  recommendation: false;
  prediction_count: number;
  report_fingerprint: string;
  summary: {
    feature_row_count: number;
    holdout_row_count: number;
    horizon_steps: number;
    model_scope: "pooled";
    security_count: number;
    selected_ridge_lambda: number;
    status: "experimental-challenger";
    target: "future_mid_return_basis_points";
  };
  dataset_manifest: {
    feature_names: string[];
    point_in_time_safe: boolean;
    future_labels_separate: boolean;
    split: {
      method: "chronological-purged";
      random_shuffle: false;
      train_rows: number;
      validation_rows: number;
      holdout_rows: number;
      train_purged_rows: number;
      validation_purged_rows: number;
    };
    leakage_checks: Array<{ control: string; status: "pass" }>;
    lineage: {
      code_fingerprint: string;
      configuration_fingerprint: string;
      dataset_rows_fingerprint: string;
      input_fingerprint: string;
    };
    dataset_manifest_fingerprint: string;
  };
  model_card: {
    name: string;
    status: "experimental-challenger";
    algorithm: "ridge-linear-regression";
    model_scope: "pooled";
    prediction_to_action_permitted: false;
    broker_routing_permitted: false;
    limitations: string[];
    evaluation: {
      holdout: MlMetrics;
      validation: MlMetrics;
      zero_change_holdout_baseline: MlMetrics;
    };
    autotune: {
      method: string;
      metric: string;
      selected_ridge_lambda: number;
      walk_forward_folds: number;
      worker_cap: number;
      candidate_cap: number;
      automatic_promotion_permitted: false;
      candidates: Array<{
        ridge_lambda: number;
        walk_forward_mean_absolute_error_basis_points: number;
      }>;
    };
    security_specific_model_gate: {
      enabled: false;
      minimum_mature_rows: number;
      required_walk_forward_improvement_basis_points: number;
      requires_data_quality_pass: true;
      requires_drift_pass: true;
      requires_human_review: true;
    };
    lineage: {
      code_fingerprint: string;
      configuration_fingerprint: string;
      dataset_manifest_fingerprint: string;
      model_fingerprint: string;
    };
  };
  sample_predictions: Array<{
    as_of_knowledge_time_utc: string;
    label_matured_at_utc: string;
    listing_id: string;
    predicted_return_basis_points: number;
    observed_future_return_basis_points: number;
    prediction_id: string;
    feature_row_id: string;
    model_fingerprint: string;
    status: "experimental-unverified-derived-claim";
    prediction_to_action_permitted: false;
  }>;
}
