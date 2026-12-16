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
