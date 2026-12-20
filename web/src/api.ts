import presentation from "./config/presentation.json";
import {
  defaultFusionPolicyText,
  fictionalBundleAt,
  initialRuntimeConfig
} from "./data/fictionalDemo";
import type {
  ConfigAuditEntry,
  ConfigKind,
  ConfigValidationResponse,
  DailyIngestionCoordinatorHealth,
  DemoBundle,
  DisclosureLevel,
  ExternalMarketReplay,
  ExternalReplayPublication,
  ExplanationResponse,
  FusionResponse,
  IdentityFieldDecision,
  IdentityResolution,
  IntakeDraft,
  IntakeResult,
  IntakeSummary,
  IngestionHealth,
  LiveMarketHealth,
  ManifestResponse,
  MarketDashboardSnapshot,
  MarketReplayResponse,
  MarketSessionRecorderHealth,
  MlDataFactoryStatus,
  MlDataMaterialization,
  MlLabReport,
  PaperLabResponse,
  RuntimeConfigResponse,
  SecurityMasterSnapshot,
  SessionOperationsStatus,
  ConnectorStatus
} from "./types";
import {
  fictionalMarketReplay,
  fictionalMarketSnapshot,
  fictionalMlLab,
  fictionalPaperLab
} from "./data/fictionalMarket";

const apiBase = import.meta.env.VITE_API_BASE ?? "";
const forceDemo = import.meta.env.VITE_FORCE_DEMO === "true";

let previewConfig = structuredClone(initialRuntimeConfig);
let previewFusionPolicy = defaultFusionPolicyText;
const previewIntakes: IntakeResult[] = [];

export async function loadInitialBundle(): Promise<DemoBundle> {
  if (forceDemo) {
    return fictionalBundleAt(
      presentation.demo.finalTime,
      previewFusionPolicy,
      previewConfig
    );
  }
  try {
    const query = temporalQuery(
      presentation.demo.entityId,
      presentation.demo.finalTime
    );
    const [explanation, fusion, manifest] = await Promise.all([
      fetchJson<ExplanationResponse>(`/v1/explanation?${query}`),
      fetchJson<FusionResponse>(`/v1/fusion?${query}`),
      fetchJson<ManifestResponse>("/v1/manifest")
    ]);
    const runtimeConfig = await fetchJson<RuntimeConfigResponse>("/v1/config").catch(
      () => ({
        ...structuredClone(initialRuntimeConfig),
        editable: false,
        scope: "server-runtime" as const
      })
    );
    return { mode: "live", explanation, fusion, manifest, runtimeConfig };
  } catch {
    return fictionalBundleAt(
      presentation.demo.finalTime,
      previewFusionPolicy,
      previewConfig
    );
  }
}

export async function loadMoment(
  at: string,
  currentMode: DemoBundle["mode"]
): Promise<Pick<DemoBundle, "explanation" | "fusion">> {
  if (forceDemo || currentMode === "snapshot") {
    const bundle = fictionalBundleAt(at, previewFusionPolicy, previewConfig);
    return { explanation: bundle.explanation, fusion: bundle.fusion };
  }
  const query = temporalQuery(presentation.demo.entityId, at);
  const [explanation, fusion] = await Promise.all([
    fetchJson<ExplanationResponse>(`/v1/explanation?${query}`),
    fetchJson<FusionResponse>(`/v1/fusion?${query}`)
  ]);
  return { explanation, fusion };
}

export async function validateConfig(
  kind: ConfigValidationResponse["kind"],
  text: string,
  mode: DemoBundle["mode"]
): Promise<ConfigValidationResponse> {
  if (forceDemo || mode === "snapshot") {
    return validatePreview(kind, text);
  }
  return fetchJson<ConfigValidationResponse>(`/v1/config/${kind}/validate`, {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: text
  });
}

export async function activateConfig(
  kind: ConfigValidationResponse["kind"],
  text: string,
  baseFingerprint: string,
  mode: DemoBundle["mode"]
): Promise<RuntimeConfigResponse> {
  if (forceDemo || mode === "snapshot") {
    const validation = await validatePreview(kind, text);
    if (!validation.valid) {
      throw new Error(validation.messages.join(" "));
    }
    const document = previewConfig.documents.find((item) => item.kind === kind);
    const expectedBase =
      kind === "fusion-policy"
        ? previewConfig.fusion_policy.fingerprint
        : kind === "state-machine"
          ? previewConfig.state_machine.fingerprint
          : kind === "runtime"
            ? `runtime-workers:${previewConfig.max_workers}`
            : document?.fingerprint ?? baseFingerprint;
    if (baseFingerprint !== expectedBase) {
      throw new Error("Configuration changed after review; reload and review again.");
    }
    const activatedAt = new Date().toISOString();
    const prior = document?.fingerprint ?? expectedBase;
    previewConfig.revision += 1;
    if (kind === "fusion-policy") {
      previewFusionPolicy = text;
      previewConfig.fusion_policy = {
        fingerprint: validation.candidate_fingerprint,
        version: configValue(text, "policy_version") ?? "1.0.0",
        text
      };
    } else if (kind === "state-machine") {
      previewConfig.state_machine = {
        fingerprint: validation.candidate_fingerprint,
        version: configValue(text, "state_machine_version") ?? "1.0.0",
        text
      };
    } else if (kind === "runtime") {
      previewConfig.max_workers = Number(configValue(text, "max_workers"));
    }
    const nextDocument = {
      kind,
      revision: (document?.revision ?? 0) + 1,
      fingerprint: validation.candidate_fingerprint,
      parent_fingerprint: prior,
      activated_at_utc: activatedAt,
      actor: "browser-preview",
      reload_class: kind === "ingestion" ? ("drain-restart" as const) : ("hot" as const),
      text
    };
    previewConfig.documents = [
      ...previewConfig.documents.filter((item) => item.kind !== kind),
      nextDocument
    ];
    previewConfig.pending_restart ||= kind === "ingestion";
    const entry: ConfigAuditEntry = {
      revision: previewConfig.revision,
      kind,
      prior_fingerprint: prior,
      active_fingerprint: validation.candidate_fingerprint,
      activated_at_utc: activatedAt,
      actor: "browser-preview",
      reload_class: nextDocument.reload_class
    };
    previewConfig.audit = [...previewConfig.audit, entry];
    return structuredClone(previewConfig);
  }
  const params = new URLSearchParams({
    base: baseFingerprint,
    at: new Date().toISOString()
  });
  return fetchJson<RuntimeConfigResponse>(`/v1/config/${kind}?${params}`, {
    method: "PUT",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: text
  });
}

export function levelFromQuestion(question: string): DisclosureLevel {
  const normalized = question.toLowerCase();
  if (/audit|verify|fingerprint|reproduce/.test(normalized)) return "audit";
  if (/source|agree|conflict|combine|truth/.test(normalized)) return "fusion";
  if (/why|evidence|change|happen/.test(normalized)) return "evidence";
  return "overview";
}

export async function loadIntakeSummary(
  mode: DemoBundle["mode"]
): Promise<IntakeSummary> {
  if (forceDemo || mode === "snapshot") {
    return {
      enabled: true,
      fictional_only: true,
      stored_receipts: 4 + previewIntakes.length,
      quarantined_receipts: previewIntakes.filter(
        (item) => item.status === "quarantined"
      ).length,
      inbox_event_records:
        5 + previewIntakes.reduce((count, item) => count + item.semantics.event_ids.length, 0),
      sealed_replay_events: 5,
      recent: previewIntakes.map((item, index) => ({
        status: item.status,
        receipt_id: item.receipt.receipt_id,
        received_at_utc: item.receipt.received_at_utc,
        source_id: `browser-preview-${index + 1}`,
        knowledge_partition: item.storage.knowledge_partition,
        raw_sha256: item.storage.raw_sha256,
        event_count: item.semantics.event_ids.length,
        semantic_duplicate_count: item.deduplication.semantic_duplicate_count
      }))
    };
  }
  return fetchJson<IntakeSummary>("/v1/intake");
}

export async function loadIngestionHealth(
  mode: DemoBundle["mode"]
): Promise<IngestionHealth> {
  if (forceDemo || mode === "snapshot") {
    return {
      enabled: true,
      effective_enabled: true,
      fictional_only: true,
      state: "caught-up",
      source: {
        connector_id: "fictional-market-stream",
        source_id: "fictional-market-stream",
        source_url: "https://stream.example.invalid/v1/trades",
        poll_interval_ms: 1000,
        caught_up_poll_interval_ms: 5000,
        max_batch_records: 2
      },
      cursor: { committed: 5, available: 5, lag: 0 },
      activity: {
        cycles: 3,
        accepted_changes: 5,
        duplicate_changes: 0,
        gap_errors: 0,
        error_count: 0,
        last_checkpoint_id:
          "sha256:1616161616161616161616161616161616161616161616161616161616161616",
        last_receipt_id:
          "sha256:1818181818181818181818181818181818181818181818181818181818181818",
        last_success_at_utc: "2026-12-16T16:00:00.000Z",
        last_error: null
      },
      storage: {
        format: "mrcdc-v1",
        compression: "mrlzss-v1",
        partition_clock: "server-received-utc",
        hot: { role: "current read projection", objects: 5, retention_days: 7 },
        warm: { role: "canonical replay source", objects: 5, retention_days: 365 },
        cold: { role: "immutable archive target", objects: 0, after_days: 365 },
        checkpoint_history: 3,
        replay_packs: 3
      },
      configuration_fingerprint:
        "sha256:1919191919191919191919191919191919191919191919191919191919191919"
    };
  }
  return fetchJson<IngestionHealth>("/v1/ingestion");
}

export async function loadMarketDashboard(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<MarketDashboardSnapshot> {
  if (forceDemo || mode === "snapshot") return fictionalMarketSnapshot();
  return fetchJson<MarketDashboardSnapshot>("/v1/market-dashboard", { signal });
}

export async function loadMarketReplay(
  mode: DemoBundle["mode"],
  entity = "issuer:ASTER",
  signal?: AbortSignal
): Promise<MarketReplayResponse> {
  if (forceDemo || mode === "snapshot") return fictionalMarketReplay();
  const query = new URLSearchParams({ entity, limit: "2000" });
  return fetchJson<MarketReplayResponse>(`/v1/market-replay?${query}`, { signal });
}

export async function loadPaperLab(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<PaperLabResponse> {
  if (forceDemo || mode === "snapshot") return fictionalPaperLab();
  return fetchJson<PaperLabResponse>("/v1/paper-lab", { signal });
}

export async function loadMlLab(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<MlLabReport> {
  if (forceDemo || mode === "snapshot") return fictionalMlLab();
  return fetchJson<MlLabReport>("/v1/ml-lab", { signal });
}

export async function loadMlDataFactory(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<MlDataFactoryStatus> {
  if (forceDemo || mode === "snapshot") {
    return {
      schema_version: "ml-data-factory-status-v1",
      editable: false,
      status: "waiting-for-sealed-replay",
      reason: "The browser preview has no private external replay. The installed local service evaluates sealed observations here.",
      counts: {
        replay_packs: 0,
        input_events: 0,
        unique_events: 0,
        symbols: 0,
        reconstructed_points: 0,
        complete_points: 0,
        incomplete_points: 0,
        crossed_or_wide_points: 0,
        resolved_points: 0,
        ambiguous_points: 0,
        unresolved_points: 0,
        not_known_at_cutoff_points: 0,
        eligible_listings: 0,
        feature_rows: 0,
        matured_labels: 0,
        pending_labels: 0
      },
      time_range: { knowledge_start_utc: null, knowledge_end_utc: null },
      lineage: {
        input_fingerprint: "sha256:" + "0".repeat(64),
        configuration_fingerprint: "sha256:" + "1".repeat(64),
        identity_policy_fingerprint: "sha256:" + "2".repeat(64)
      },
      storage: {
        source: "sealed-external-replay",
        partitioning: ["knowledge-date", "security", "feature-set", "label-definition"],
        compression: "mrlzss-v1",
        redistribution_scope: "private-local-only"
      },
      automatic_model_training_permitted: false,
      prediction_to_action_permitted: false,
      broker_routing_permitted: false,
      orders_permitted: false
    };
  }
  return fetchJson<MlDataFactoryStatus>("/v1/ml-data-factory", { signal });
}

export async function materializeMlData(
  mode: DemoBundle["mode"]
): Promise<MlDataMaterialization> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("Private external data is unavailable in browser preview mode.");
  }
  return fetchJson<MlDataMaterialization>("/v1/ml-data-factory/materialize", {
    method: "POST"
  });
}

export async function loadSecurityMaster(
  mode: DemoBundle["mode"],
  query = ""
): Promise<SecurityMasterSnapshot> {
  if (forceDemo || mode === "snapshot") return fictionalSecurityMaster(query);
  const parameters = new URLSearchParams({ limit: "50" });
  if (query.trim()) parameters.set("q", query.trim());
  return fetchJson<SecurityMasterSnapshot>(`/v1/security-master?${parameters}`);
}

export async function resolveSecurityMaster(
  mode: DemoBundle["mode"],
  symbol: string,
  at?: string
): Promise<IdentityResolution> {
  if (forceDemo || mode === "snapshot") {
    return fictionalIdentityResolution(symbol, at);
  }
  const parameters = new URLSearchParams({ symbol });
  if (at) parameters.set("at", at);
  return fetchJson<IdentityResolution>(
    `/v1/security-master/resolve?${parameters}`
  );
}

export async function loadConnectorStatus(
  mode: DemoBundle["mode"]
): Promise<ConnectorStatus> {
  if (forceDemo || mode === "snapshot") {
    return {
      market_data: {
        provider_id: "alpaca-market-data",
        enabled: false,
        deployment_enabled: false,
        local_start_permitted: false,
        credentials_configured: false,
        credential_store: "macos-keychain",
        feed: "sip",
        transport_state: "disabled",
        channels: ["trade", "quote", "trading-status"],
        orders_permitted: false
      },
      security_master: {
        provider_id: "market-radar-multi-source-projection",
        enabled: true,
        source_url: "https://www.sec.gov/files/company_tickers_exchange.json",
        refresh_interval_hours: 24,
        providers: ["sec-edgar-company-tickers-exchange", "alpaca-paper-assets"],
        alpaca_enabled: true,
        automatic_refresh_enabled: false,
        alpaca_source_url:
          "https://paper-api.alpaca.markets/v2/assets?status=active&asset_class=us_equity",
        alpaca_refresh_interval_hours: 24,
        alpaca_refresh_state: "waiting-for-credentials",
        last_alpaca_refresh_at_utc: null,
        last_alpaca_error: null,
        orders_permitted: false
      }
    };
  }
  return fetchJson<ConnectorStatus>("/v1/connectors");
}

export async function loadLiveMarket(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<LiveMarketHealth> {
  if (forceDemo || mode === "snapshot") return previewLiveMarket();
  return fetchJson<LiveMarketHealth>("/v1/live-market", { signal });
}

export async function storeAlpacaMarketCredentials(
  mode: DemoBundle["mode"],
  keyId: string,
  secretKey: string
): Promise<LiveMarketHealth> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A private local service is required to use macOS Keychain.");
  }
  const body = [
    "MARKET-RADAR-ALPACA-CREDENTIALS/1",
    `key_id=${keyId}`,
    `secret_key=${secretKey}`,
    ""
  ].join("\n");
  return fetchJson<LiveMarketHealth>("/v1/live-market/credentials", {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body
  });
}

export async function forgetAlpacaMarketCredentials(
  mode: DemoBundle["mode"]
): Promise<LiveMarketHealth> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A private local service is required to use macOS Keychain.");
  }
  return fetchJson<LiveMarketHealth>("/v1/live-market/credentials", {
    method: "DELETE"
  });
}

export async function startLiveMarket(
  mode: DemoBundle["mode"],
  feed: "iex" | "sip" | "delayed_sip" | "test",
  symbols: string[]
): Promise<LiveMarketHealth> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A private local service is required to start external observation.");
  }
  const body = [
    "live_market_version=1.0.0",
    `feed=${feed}`,
    `symbols=${symbols.join(",")}`,
    "timeout_seconds=15",
    "max_reconnect_attempts=5",
    "gap_backfill_enabled=true",
    "gap_backfill_page_limit=1000",
    "gap_backfill_max_pages=4",
    "gap_backfill_max_symbols=5",
    ""
  ].join("\n");
  return fetchJson<LiveMarketHealth>("/v1/live-market/start", {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body
  });
}

export async function stopLiveMarket(
  mode: DemoBundle["mode"]
): Promise<LiveMarketHealth> {
  if (forceDemo || mode === "snapshot") return previewLiveMarket();
  return fetchJson<LiveMarketHealth>("/v1/live-market/stop", {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: ""
  });
}

export async function publishLiveMarketReplay(
  mode: DemoBundle["mode"]
): Promise<ExternalReplayPublication> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A private local service is required to seal external replay data.");
  }
  return fetchJson<ExternalReplayPublication>("/v1/live-market/replay/publish", {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: ""
  });
}

export async function loadExternalMarketReplay(
  mode: DemoBundle["mode"],
  symbol: string
): Promise<ExternalMarketReplay> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A private local service is required to read external replay data.");
  }
  const query = new URLSearchParams({ symbol, limit: "2000" });
  return fetchJson<ExternalMarketReplay>(`/v1/live-market/replay?${query}`);
}

export async function loadMarketSessionRecorder(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<MarketSessionRecorderHealth> {
  if (forceDemo || mode === "snapshot") return previewMarketSessionRecorder();
  return fetchJson<MarketSessionRecorderHealth>("/v1/live-market/recorder", { signal });
}

export async function setMarketSessionRecorderEnabled(
  mode: DemoBundle["mode"],
  recorder: MarketSessionRecorderHealth,
  enabled: boolean
): Promise<MarketSessionRecorderHealth> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A private local service is required to change the session recorder.");
  }
  const configuration = recorder.configuration_text.replace(
    /^enabled=(?:true|false)$/m,
    `enabled=${enabled}`
  );
  return fetchJson<MarketSessionRecorderHealth>("/v1/live-market/recorder", {
    method: "PUT",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: configuration
  });
}

function previewLiveMarket(): LiveMarketHealth {
  return {
    provider_id: "alpaca-market-data",
    state: "idle",
    running: false,
    credentials_configured: false,
    credential_store: "macos-keychain",
    feed: null,
    symbols: [],
    configuration_fingerprint: null,
    gap_backfill_config: null,
    started_at_utc: null,
    connection_attempts: 0,
    reconnects: 0,
    gap_markers: 0,
    gap_backfill_attempts: 0,
    gap_backfill_succeeded: 0,
    gap_backfill_failed: 0,
    gap_backfill_pages: 0,
    gap_backfill_observations: 0,
    gap_backfill_events: 0,
    replay_publications: 0,
    sealed_replay_events: 0,
    frames_received: 0,
    observations_received: 0,
    semantic_duplicates: 0,
    canonical_events_written: 0,
    quarantined_frames: 0,
    dedupe_window_resets: 0,
    last_receipt_id: null,
    last_provider_at_utc: null,
    last_received_at_utc: null,
    last_gap_id: null,
    last_gap_status: null,
    last_gap_reconciled_at_utc: null,
    last_replay_fingerprint: null,
    last_replay_published_at_utc: null,
    last_error: null,
    orders_permitted: false,
    truth_status: "external-source-observations-not-canonical-truth",
    recent: []
  };
}

function previewMarketSessionRecorder(): MarketSessionRecorderHealth {
  return {
    schema_version: "market-session-recorder-v1",
    enabled: false,
    editable: false,
    scheduler_running: false,
    state: "not-started",
    credentials_configured: false,
    feed: "iex",
    symbols: ["SPY", "AAPL", "MSFT"],
    timezone: "America/New_York",
    calendar_source_url: "https://www.nyse.com/trade/hours-calendars",
    calendar_valid_from: "2026-01-01",
    calendar_valid_through: "2028-12-31",
    configuration_fingerprint: "sha256:preview",
    configuration_text: "",
    timestamp_resolution: "microsecond",
    evaluated_at_utc: null,
    current_window: null,
    next_window: null,
    owned_session_date: null,
    last_action_at_utc: null,
    last_summary_fingerprint: null,
    last_summary_at_utc: null,
    last_replay_fingerprint: null,
    last_error: null,
    identity_readiness: previewIdentityReadiness(),
    orders_permitted: false
  };
}

function previewIdentityReadiness(): DailyIngestionCoordinatorHealth["identity"] {
  return {
    state: "waiting-for-identity",
    ready: false,
    reason: "The browser preview has no private committed Alpaca identity snapshot.",
    provider_id: "alpaca-paper-assets",
    snapshot_id: null,
    snapshot_received_at_utc: null,
    receipt_id: null,
    raw_artifact_id: null,
    missing_symbols: ["SPY", "AAPL", "MSFT"],
    age_seconds: null,
    maximum_age_hours: 24,
    last_refresh_error: null
  };
}

export async function loadDailyIngestionCoordinator(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<DailyIngestionCoordinatorHealth> {
  if (forceDemo || mode === "snapshot") {
    return {
      schema_version: "daily-ingestion-coordinator-v1",
      enabled: false,
      editable: false,
      scheduler_running: false,
      state: "waiting-for-identity",
      evaluated_at_utc: new Date().toISOString(),
      timestamp_resolution: "microsecond",
      configuration_fingerprint: "sha256:preview",
      identity: previewIdentityReadiness(),
      session: {
        last_session_date: null,
        last_summary_fingerprint: null,
        last_replay_fingerprint: null,
        materialization_state: "waiting-for-session",
        last_materialization_id: null,
        last_materialized_at_utc: null,
        feature_rows: 0,
        matured_labels: 0,
        last_error: null
      },
      controls: {
        identity_before_observation: true,
        automatic_sealing: true,
        automatic_materialization: true,
        automatic_model_training_permitted: false,
        prediction_to_action_permitted: false,
        broker_routing_permitted: false,
        orders_permitted: false
      }
    };
  }
  return fetchJson<DailyIngestionCoordinatorHealth>("/v1/daily-ingestion", { signal });
}

export async function loadSessionOperations(
  mode: DemoBundle["mode"],
  signal?: AbortSignal
): Promise<SessionOperationsStatus> {
  if (forceDemo || mode === "snapshot") return previewSessionOperations();
  return fetchJson<SessionOperationsStatus>("/v1/session-operations", { signal });
}

export async function runSessionPreflight(
  mode: DemoBundle["mode"]
): Promise<SessionOperationsStatus> {
  if (forceDemo || mode === "snapshot") {
    const preview = previewSessionOperations();
    return { ...preview, preflight_persisted: true };
  }
  return fetchJson<SessionOperationsStatus>("/v1/session-operations", {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: ""
  });
}

function previewSessionOperations(): SessionOperationsStatus {
  const recorder = previewMarketSessionRecorder();
  const live = previewLiveMarket();
  const daily: DailyIngestionCoordinatorHealth = {
    schema_version: "daily-ingestion-coordinator-v1",
    enabled: false,
    editable: false,
    scheduler_running: false,
    state: "waiting-for-identity",
    evaluated_at_utc: new Date().toISOString(),
    timestamp_resolution: "microsecond",
    configuration_fingerprint: "sha256:preview",
    identity: previewIdentityReadiness(),
    session: {
      last_session_date: null,
      last_summary_fingerprint: null,
      last_replay_fingerprint: null,
      materialization_state: "waiting-for-session",
      last_materialization_id: null,
      last_materialized_at_utc: null,
      feature_rows: 0,
      matured_labels: 0,
      last_error: null
    },
    controls: {
      identity_before_observation: true,
      automatic_sealing: true,
      automatic_materialization: true,
      automatic_model_training_permitted: false,
      prediction_to_action_permitted: false,
      broker_routing_permitted: false,
      orders_permitted: false
    }
  };
  const checks = [
    { control_id: "MR-OPS-KEYCHAIN-001", label: "Credentials", status: "fail" as const, critical: true, observation: "Private Keychain status is unavailable in the public preview." },
    { control_id: "MR-OPS-IDENTITY-001", label: "Security identity", status: "fail" as const, critical: true, observation: daily.identity.reason },
    { control_id: "MR-OPS-SCHEDULER-001", label: "Session scheduler", status: "fail" as const, critical: true, observation: "The browser preview does not run private schedulers." },
    { control_id: "MR-OPS-STREAM-001", label: "Observed stream proof", status: "pending" as const, critical: false, observation: "No private stream evidence is available in this preview." }
  ];
  return {
    schema_version: "session-operations-v1",
    evaluated_at_utc: new Date().toISOString(),
    timestamp_resolution: "microsecond",
    state: "blocked",
    preflight_persisted: false,
    checks,
    storage: { hot_objects: 0, warm_objects: 0, cold_objects: 0, checkpoint_history: 0, replay_packs: 0 },
    rehearsal: { feed: "test", symbol: "FAKEPACA", timeout_seconds: 10, poll_milliseconds: 500, proves: "credential and transport path only", does_not_prove: "IEX entitlement or market-data quality" },
    policy: { configuration_fingerprint: "sha256:preview", preflight_max_age_minutes: 60, maximum_unresolved_gaps: 0, maximum_quarantined_frames: 0 },
    recorder,
    live_market: live,
    daily_ingestion: daily,
    audit_reference: null,
    last_preflight: null,
    controls: { automatic_model_training_permitted: false, prediction_to_action_permitted: false, broker_routing_permitted: false, orders_permitted: false }
  };
}

export async function refreshSecurityMaster(
  mode: DemoBundle["mode"],
  contact: string
): Promise<SecurityMasterSnapshot> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A live local API is required to refresh external provider claims.");
  }
  return fetchJson<SecurityMasterSnapshot>("/v1/security-master/refresh", {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: contact
  });
}

export async function refreshAlpacaSecurityMaster(
  mode: DemoBundle["mode"]
): Promise<SecurityMasterSnapshot> {
  if (forceDemo || mode === "snapshot") {
    throw new Error("A private local service is required to load Alpaca asset claims.");
  }
  return fetchJson<SecurityMasterSnapshot>("/v1/security-master/refresh/alpaca", {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body: ""
  });
}

function fictionalSecurityMaster(query: string): SecurityMasterSnapshot {
  const snapshot = fictionalMarketSnapshot();
  const normalized = query.trim().toLowerCase();
  const universe = [
    ...snapshot.instruments,
    {
      ...snapshot.instruments[0]!,
      issuer_id: "issuer:NIMBUS",
      security_id: "security:NIMBUS-COMMON",
      listing_id: "listing:FICTIONAL-NMBF",
      symbol: "NMBF",
      company_name: "Nimbus Cloudworks"
    },
    {
      ...snapshot.instruments[0]!,
      issuer_id: "issuer:HARBOR",
      security_id: "security:HARBOR-COMMON",
      listing_id: "listing:FICTIONAL-HBRF",
      symbol: "HBRF",
      company_name: "Harbor Consumer Group"
    },
    {
      ...snapshot.instruments[0]!,
      issuer_id: "issuer:QUANTA",
      security_id: "security:QUANTA-COMMON",
      listing_id: "listing:FICTIONAL-QNTF",
      symbol: "QNTF",
      company_name: "Quanta Grid Labs"
    }
  ];
  const entries = universe
    .filter(
      (instrument) =>
        !normalized ||
        instrument.symbol.toLowerCase().includes(normalized) ||
        instrument.company_name.toLowerCase().includes(normalized)
    )
    .map((instrument, index) => ({
      claim_id: `sha256:${String(index + 41).repeat(64).slice(0, 64)}`,
      issuer_id: instrument.issuer_id,
      security_id: instrument.security_id,
      listing_id: instrument.listing_id,
      symbol_assignment_id: `symbol-assignment:fictional:${instrument.symbol}`,
      cik: null,
      company_name: instrument.company_name,
      symbol: instrument.symbol,
      exchange: instrument.venue,
      asset_id: null,
      asset_class: "us_equity",
      asset_status: "fictional",
      tradable: null,
      provider_id: "fictional-market-session",
      source_claim_count: 1,
      providers: ["fictional-market-session"],
      conflict_count: 0,
      truth_status: "unverified-provider-claim" as const,
      provider_record_id: `provider-record:fictional:${instrument.symbol}`
    }));
  return {
    mode: "fictional-seed",
    fictional: true,
    snapshot_id:
      "sha256:2121212121212121212121212121212121212121212121212121212121212121",
    provider_id: "fictional-market-session",
    source_url: "https://stream.example.invalid/v1/trades",
    source_published_at_utc: null,
    received_at_utc: snapshot.generated_at_utc,
    computed_at_utc: snapshot.generated_at_utc,
    raw_artifact_id:
      "sha256:2222222222222222222222222222222222222222222222222222222222222222",
    receipt_id:
      "sha256:2323232323232323232323232323232323232323232323232323232323232323",
    truth_status: "provider-claims-not-canonical-truth",
    counts: {
      entries: universe.length,
      issuers: universe.length,
      exchanges: 1,
      semantic_duplicates: 0,
      returned: entries.length
    },
    entries
  };
}

function fictionalIdentityResolution(symbol: string, at?: string): IdentityResolution {
  const snapshot = fictionalSecurityMaster(symbol);
  const matchedCandidates = snapshot.entries
    .filter((entry) => entry.symbol === symbol)
    .map((entry) => ({
      claim_id: entry.claim_id,
      company_id: entry.issuer_id,
      security_id: entry.security_id,
      listing_id: entry.listing_id,
      symbol_assignment_id: entry.symbol_assignment_id,
      company_name: entry.company_name,
      symbol: entry.symbol,
      venue: entry.exchange,
      cik: entry.cik,
      asset_id: entry.asset_id,
      asset_class: entry.asset_class,
      asset_status: entry.asset_status,
      tradable: entry.tradable,
      provider_id: entry.provider_id,
      snapshot_id: snapshot.snapshot_id,
      provider_record_id: entry.provider_record_id,
      source_url: snapshot.source_url,
      receipt_id: snapshot.receipt_id,
      assignment_known_from_utc: snapshot.received_at_utc,
      assignment_known_to_utc: null,
      valid_time_basis:
        "first-observed-by-market-radar-not-source-effective-time" as const
    }));
  const unavailableAtCutoff = Boolean(
    at && Date.parse(at) < Date.parse(snapshot.received_at_utc)
  );
  const candidates = unavailableAtCutoff ? [] : matchedCandidates;
  const status: IdentityResolution["status"] = unavailableAtCutoff
    ? "not-known-at-cutoff"
    : candidates.length === 1
      ? "resolved-provisional"
      : candidates.length > 1
        ? "ambiguous"
        : "unresolved";
  const digestSeed = symbol
    .split("")
    .reduce((sum, character) => sum + character.charCodeAt(0), 0)
    .toString(16)
    .padStart(2, "0");
  return {
    schema_version: "identity-resolution-v2",
    resolution_id: `sha256:${digestSeed.repeat(32).slice(0, 64)}`,
    status,
    provisional: true,
    observed_symbol: symbol,
    provider_subject_id: `listing:provider-projection:alpaca:${symbol}`,
    knowledge_at_utc: at ?? snapshot.received_at_utc,
    snapshot_id: snapshot.snapshot_id,
    snapshot_received_at_utc: snapshot.received_at_utc,
    provider_id: snapshot.provider_id,
    policy: {
      version: "2.0.0",
      fingerprint:
        "sha256:2424242424242424242424242424242424242424242424242424242424242424",
      provider_priority: [
        "sec-edgar-company-tickers-exchange",
        "alpaca-paper-assets",
        "fictional-market-session"
      ],
      company_name_provider_priority: [
        "sec-edgar-company-tickers-exchange",
        "alpaca-paper-assets",
        "fictional-market-session"
      ],
      security_type_provider_priority: [
        "alpaca-paper-assets",
        "sec-edgar-company-tickers-exchange",
        "fictional-market-session"
      ],
      venue_provider_priority: [
        "alpaca-paper-assets",
        "sec-edgar-company-tickers-exchange",
        "fictional-market-session"
      ],
      symbol_provider_priority: [
        "alpaca-paper-assets",
        "sec-edgar-company-tickers-exchange",
        "fictional-market-session"
      ],
      status_provider_priority: ["alpaca-paper-assets"],
      tradable_provider_priority: ["alpaca-paper-assets"],
      symbol_match: "exact-case-sensitive",
      identity_join: "exact-symbol-and-normalized-venue",
      knowledge_time_rule: "snapshot-received-at-or-before-cutoff",
      conflict_action: "retain-all-claims-and-project-by-policy",
      ambiguity_action: "retain-provider-subject",
      unmatched_action: "retain-provider-subject",
      max_candidates: 25
    },
    selected: candidates.length === 1 ? candidates[0]! : null,
    candidate_count: candidates.length,
    identity_cluster_count: candidates.length,
    snapshots_considered: unavailableAtCutoff ? 0 : 1,
    candidates,
    field_projection:
      candidates.length === 1
        ? {
            agreement_count: 0,
            conflict_count: 0,
            single_source_count: 4,
            providers: ["fictional-market-session"],
            fields: [
              ["company_name", candidates[0]!.company_name],
              ["security_type", candidates[0]!.asset_class ?? "us_equity"],
              ["venue", candidates[0]!.venue],
              ["symbol", candidates[0]!.symbol]
            ].map(([field, value]) => ({
              field,
              selected_value: value,
              selected_provider: "fictional-market-session",
              agreement: "single-source" as const,
              evidence: [
                {
                  provider_id: "fictional-market-session",
                  value,
                  claim_id: candidates[0]!.claim_id,
                  receipt_id: candidates[0]!.receipt_id,
                  snapshot_id: snapshot.snapshot_id,
                  known_from_utc: snapshot.received_at_utc
                }
              ]
            })) as IdentityFieldDecision[]
          }
        : null,
    rationale: unavailableAtCutoff
      ? "The active snapshot was received after the requested knowledge-time cutoff and cannot be used without look-ahead."
      : candidates.length === 1
        ? "Exactly one case-sensitive symbol claim was known by the cutoff; it is the provisional best-available projection."
        : candidates.length > 1
          ? "Multiple claims share the symbol, so policy retained the immutable provider subject instead of guessing."
          : "No claim matched the symbol, so policy retained the immutable provider subject.",
    uncertainties: [
      "The source does not supply a permanent security identifier or authoritative effective dates.",
      "Known-from time is Market Radar receipt time, not source-effective valid time.",
      "Names, symbols, and venues remain source claims rather than objective truth."
    ],
    truth_status: "policy-projected-best-available-claim",
    observation_subject_rewritten: false,
    orders_permitted: false
  };
}

export async function storeFictionalObservation(
  draft: IntakeDraft,
  mode: DemoBundle["mode"]
): Promise<IntakeResult> {
  const body = fixtureFromDraft(draft);
  if (forceDemo || mode === "snapshot") {
    const now = new Date().toISOString();
    const raw = await sha256Identifier(body);
    const event = await sha256Identifier(
      [
        draft.observation_kind,
        draft.subject_id,
        draft.source_url,
        draft.measure,
        draft.value
      ].join("|")
    );
    const receipt = await sha256Identifier(`${now}|${raw}|${previewIntakes.length}`);
    const result: IntakeResult = {
      status: "accepted",
      fictional: true,
      receipt: {
        receipt_id: receipt,
        received_at_utc: now,
        raw_sha256: raw.replace("sha256:", "")
      },
      storage: {
        knowledge_partition: `knowledge_date=${now.slice(0, 10)}`,
        raw_uri: `browser-preview://${raw}`,
        raw_sha256: raw.replace("sha256:", ""),
        byte_length: new TextEncoder().encode(body).length
      },
      quality: {
        report_id: await sha256Identifier(`quality|${receipt}`),
        conforms: true,
        checks: [
          { control_id: "MR-DATA-001", status: "pass", message: "Payload is non-empty" },
          { control_id: "MR-SEC-INPUT-001", status: "pass", message: "Fictional source is allowlisted" },
          { control_id: "MR-SEM-INGEST-000", status: "pass", message: "Semantic checks passed" }
        ]
      },
      semantics: { conforms: true, report_count: 1, event_ids: [event] },
      deduplication: { semantic_duplicate_count: 0, new_semantic_event_count: 1 },
      sealed_replay_updated: false,
      message:
        "Stored in this browser preview. The sealed replay is unchanged pending review and publish."
    };
    previewIntakes.push(result);
    return result;
  }
  const query = new URLSearchParams({
    connector_id: draft.connector_id,
    source_id: draft.source_id,
    source_url: draft.source_url
  });
  return fetchJson<IntakeResult>(`/v1/intake?${query}`, {
    method: "POST",
    headers: { "Content-Type": "text/plain; charset=utf-8" },
    body
  });
}

function fixtureFromDraft(draft: IntakeDraft): string {
  const fields = [draft.subject_id, draft.measure, draft.value];
  if (fields.some((value) => !value.trim() || /[|\r\n\0]/.test(value))) {
    throw new Error("Subject, field, and value must be present and cannot contain line breaks or pipes.");
  }
  return [
    "MARKET-RADAR-FICTIONAL/1",
    `source_url=${draft.source_url}`,
    "fictional=true",
    "---",
    `${draft.observation_kind}|${draft.subject_id}|||1|${draft.measure}|${draft.value}|observation`,
    ""
  ].join("\n");
}

async function validatePreview(
  kind: ConfigKind,
  text: string
): Promise<ConfigValidationResponse> {
  const messages: string[] = [];
  if (text.length === 0 || text.length > 16_384) {
    messages.push("The configuration must be between 1 and 16,384 characters.");
  }
  if (kind === "fusion-policy") {
    const rule = configValue(text, "field.issuer_status");
    if (
      rule !== "FilingObservation>BroadcastObservation" &&
      rule !== "BroadcastObservation>FilingObservation"
    ) {
      messages.push("Choose either the filing or broadcast as the first source.");
    }
  }
  if (kind === "runtime") {
    const workers = Number(configValue(text, "max_workers"));
    if (!Number.isInteger(workers) || workers < 1 || workers > 32) {
      messages.push("Background work must stay between 1 and 32 workers.");
    }
  }
  if (kind === "state-machine") {
    const required = [
      "TradeObservation=market-observed",
      "FilingObservation=filing-evidence-available",
      "BroadcastObservation=attention-observed"
    ];
    if (!required.every((line) => text.includes(line))) {
      messages.push("A state mapping conflicts with the current ontology contract.");
    }
  }
  if (kind === "market-states") {
    for (const key of [
      "lookback_points",
      "bull_return_basis_points",
      "bear_return_basis_points",
      "allowed_transitions"
    ]) {
      if (configValue(text, key) === undefined) {
        messages.push(`Market-state configuration is missing ${key}.`);
      }
    }
  }
  if (kind === "strategy-lab" && configValue(text, "lookback_points") === undefined) {
    messages.push("Strategy configuration is missing lookback_points.");
  }
  if (kind === "paper-simulation") {
    for (const key of ["allow_margin", "allow_shorting", "allow_options", "broker_routing"]) {
      if (configValue(text, key) !== "false") {
        messages.push(`${key} must remain false.`);
      }
    }
  }
  if (kind === "ingestion") {
    const sourceUrl = configValue(text, "source_url");
    if (!sourceUrl?.startsWith("https://") || !sourceUrl.includes(".example.invalid/")) {
      messages.push("The preview ingestion source must remain fictional and non-resolving.");
    }
  }
  const fingerprint = await sha256Identifier(text);
  return {
    valid: messages.length === 0,
    kind,
    candidate_fingerprint: fingerprint,
    affected_projection_count: kind === "fusion-policy" ? 1 : 0,
    affected_state_count: kind === "state-machine" ? 1 : 0,
    messages: messages.length === 0 ? ["All semantic and safety checks passed."] : messages
  };
}

async function sha256Identifier(value: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return `sha256:${Array.from(new Uint8Array(digest), (byte) =>
    byte.toString(16).padStart(2, "0")
  ).join("")}`;
}

function configValue(text: string, key: string): string | undefined {
  return text
    .split("\n")
    .map((line) => line.trim())
    .find((line) => line.startsWith(`${key}=`))
    ?.slice(key.length + 1);
}

function temporalQuery(entity: string, at: string): string {
  return new URLSearchParams({ entity, at }).toString();
}

async function fetchJson<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${apiBase}${path}`, {
    ...init,
    headers: { Accept: "application/json", ...init?.headers }
  });
  if (!response.ok) {
    const detail = await response.text();
    throw new Error(detail || `Request failed with status ${response.status}`);
  }
  return (await response.json()) as T;
}
