import type {
  DemoBundle,
  ExplanationResponse,
  FusionProjection,
  FusionResponse,
  ManifestResponse,
  RuntimeConfigResponse
} from "../types";

export const defaultFusionPolicyText = [
  "policy_version=1.0.0",
  "field.last_price_usd=TradeObservation",
  "field.issuer_status=FilingObservation>BroadcastObservation",
  "field.filing_accession=FilingObservation",
  ""
].join("\n");

export const defaultStateMachineText = [
  "state_machine_version=1.0.0",
  "TradeObservation=market-observed",
  "FilingObservation=filing-evidence-available",
  "BroadcastObservation=attention-observed",
  ""
].join("\n");

const explanation: ExplanationResponse = {
  answer_type: "why-semantic-state",
  answer:
    "At the requested knowledge time, the derived semantic state is market-observed+filing-evidence-available+attention-observed.",
  subject_id: "issuer:ASTER",
  knowledge_time_utc: "2026-12-16T16:00:00.000Z",
  semantic_state: "market-observed+filing-evidence-available+attention-observed",
  state_fingerprint:
    "sha256:d78411481f62eccfc9863e07eba6bfeeab5ba99bdc4fa93e2a30a4fce7e7d35d",
  evidence: [
    {
      transition_id:
        "sha256:bcbad04c91ed4a7a88b49d4e5029595bcb760541338cb717152924693c7f523a",
      asserted_state: "market-observed",
      event_id:
        "sha256:e7b861551fc7d78fdf8c536c278a03779a6f2d059b1d13de6d9ba8d901df7af2",
      observation_kind: "TradeObservation",
      source_url: "https://market.example.invalid/day/2026-12-16",
      first_seen_at_utc: "2026-12-16T14:30:01.000Z",
      receipt_ids: [
        "sha256:7f9055d3f9d3d9047772757ea18c9082101a5c67f80fb5132070aab83e6f3223",
        "sha256:888d0b5a7d78bd13cac488fb72a74511892bf9daaedbe40c262ff162cb5e9e45"
      ]
    },
    {
      transition_id:
        "sha256:f8abf78190d5952e3b3efadd1a38a153f4b087e22c7e0ee95efc62b5aad18fd5",
      asserted_state: "filing-evidence-available",
      event_id:
        "sha256:b75f28dc8ad44524553b509dd3d6ecd18f622853a5a5a81be6a0b52eecbc858b",
      observation_kind: "FilingObservation",
      source_url: "https://filings.example.invalid/accession/ASTER-001",
      first_seen_at_utc: "2026-12-16T14:32:00.000Z",
      receipt_ids: [
        "sha256:18f0ca8005875aac924781ca689af4ffe0294360a8e4fdc7bc8c4f45ead2b401"
      ]
    },
    {
      transition_id:
        "sha256:ac4fcf96064b47b8e0ca2e84a731d8c712de356e558a732caa2febd3a577d8f1",
      asserted_state: "attention-observed",
      event_id:
        "sha256:50e311ebb856c80d76004425e24a72e35d513dfde62926c0aec31659b3f07608",
      observation_kind: "BroadcastObservation",
      source_url: "https://radio.example.invalid/program/segment-7",
      first_seen_at_utc: "2026-12-16T14:34:01.000Z",
      receipt_ids: [
        "sha256:aa1d9fa166cc630fca246ef33d920302dc0cfb84d11eb89eb509ced6a42b364d"
      ]
    }
  ],
  limitations: [
    "A derived projection is not proof that a source assertion is true.",
    "The Rust validator covers the typed vertical-slice subset; full SHACL validation remains a CI gate."
  ]
};

const fusion: FusionResponse = {
  projection_type: "derived-field-fusion",
  projections: [
    {
      projection_id:
        "sha256:fc4875cd4bd46d8977f968a4eb42a89fd429165124dc7b03ead8a860beb02baa",
      projection_type: "derived-best-available",
      subject_id: "issuer:ASTER",
      field: "filing_accession",
      selected_value: "ASTER-001",
      selected_event_id:
        "sha256:7da93be4e18e6869362838dbe0c2cea6f6bf46dcb13f808030a8534363b22074",
      conflicting_values: false,
      unresolved: false,
      as_of_utc: "2026-12-16T16:00:00.000Z",
      policy_id:
        "sha256:d8a97d93762d3e20be729e4f52de153512215d325760d4e662dea647c61e9238",
      candidates: [
        {
          event_id:
            "sha256:7da93be4e18e6869362838dbe0c2cea6f6bf46dcb13f808030a8534363b22074",
          kind: "FilingObservation",
          value: "ASTER-001",
          source_url: "https://filings.example.invalid/accession/ASTER-001",
          first_seen_at_utc: "2026-12-16T14:32:00.000Z",
          policy_priority: 0
        }
      ]
    },
    {
      projection_id:
        "sha256:36d50fc1255a274d4f0fee211ecb6992270dc6c04613ae34ec818c7159579760",
      projection_type: "derived-best-available",
      subject_id: "issuer:ASTER",
      field: "issuer_status",
      selected_value: "operating",
      selected_event_id:
        "sha256:b75f28dc8ad44524553b509dd3d6ecd18f622853a5a5a81be6a0b52eecbc858b",
      conflicting_values: true,
      unresolved: false,
      as_of_utc: "2026-12-16T16:00:00.000Z",
      policy_id:
        "sha256:d8a97d93762d3e20be729e4f52de153512215d325760d4e662dea647c61e9238",
      candidates: [
        {
          event_id:
            "sha256:b75f28dc8ad44524553b509dd3d6ecd18f622853a5a5a81be6a0b52eecbc858b",
          kind: "FilingObservation",
          value: "operating",
          source_url: "https://filings.example.invalid/accession/ASTER-001",
          first_seen_at_utc: "2026-12-16T14:32:00.000Z",
          policy_priority: 0
        },
        {
          event_id:
            "sha256:50e311ebb856c80d76004425e24a72e35d513dfde62926c0aec31659b3f07608",
          kind: "BroadcastObservation",
          value: "rumored-pause",
          source_url: "https://radio.example.invalid/program/segment-7",
          first_seen_at_utc: "2026-12-16T14:34:01.000Z",
          policy_priority: 1
        }
      ]
    },
    {
      projection_id:
        "sha256:3dae98a5943f6f452c50028391360fcf22584d028b655965e22b5e8761ea9f84",
      projection_type: "derived-best-available",
      subject_id: "issuer:ASTER",
      field: "last_price_usd",
      selected_value: "10.00",
      selected_event_id:
        "sha256:e7b861551fc7d78fdf8c536c278a03779a6f2d059b1d13de6d9ba8d901df7af2",
      conflicting_values: false,
      unresolved: false,
      as_of_utc: "2026-12-16T16:00:00.000Z",
      policy_id:
        "sha256:d8a97d93762d3e20be729e4f52de153512215d325760d4e662dea647c61e9238",
      candidates: [
        {
          event_id:
            "sha256:e7b861551fc7d78fdf8c536c278a03779a6f2d059b1d13de6d9ba8d901df7af2",
          kind: "TradeObservation",
          value: "10.00",
          source_url: "https://market.example.invalid/day/2026-12-16",
          first_seen_at_utc: "2026-12-16T14:30:01.000Z",
          policy_priority: 0
        }
      ]
    }
  ]
};

const manifest: ManifestResponse = {
  manifest_schema_version: "1.0.0",
  manifest_id:
    "sha256:f56ebb7bdb7d9e4f53b9ef6088b9f669a5a2ff7086c613038a36974723c57d94",
  environment: "fictional-demo",
  artifact_type: "canonical-event-tape",
  partition: {
    knowledge_date_utc: "2026-12-16",
    source_id: "fictional-mixed-sources"
  },
  record_count: 5,
  fingerprints: {
    code: "sha256:3b4a7e7e599893b92e2c2790a67885e2914dabbea2f742643cf9852afb96605a",
    configuration:
      "sha256:e2cf874aacd06efeec6eb4892b2d8ede3f1a3e510dc1aa6847f7cdfbd7327f72",
    fusion_policy:
      "sha256:d8a97d93762d3e20be729e4f52de153512215d325760d4e662dea647c61e9238",
    ontology:
      "sha256:6b465b22fdbf89e2771517e95d7d529af4640821ad3a5af14eaaf02cf50b64f3",
    runtime:
      "sha256:25bbebe264a0df32791bfe8d404281434d92b6044e5af09ac96ac946229888b2",
    schema:
      "sha256:7f5526c195dc02968a08519b2721376734ed4d175611ae8d742c1f8c3cd6126f",
    shapes:
      "sha256:9f2f4435fa91a799c940454788b65ab84e7cf6d89730e6ee95604bb5f0587b0b",
    state_machine:
      "sha256:5dd1dbc08a9740f33bda2e3917b55964358741ecb6d2a503c7bcfe1367cbb117"
  },
  quality_counts: {
    late: 0,
    corrected: 0,
    deleted: 0,
    quarantined: 0,
    duplicate_receipts: 1
  }
};

export const initialRuntimeConfig: RuntimeConfigResponse = {
  editable: true,
  scope: "browser-preview",
  revision: 0,
  max_workers: 4,
  state_machine: {
    fingerprint: manifest.fingerprints.state_machine ?? "",
    version: "1.0.0",
    text: defaultStateMachineText
  },
  fusion_policy: {
    fingerprint: manifest.fingerprints.fusion_policy ?? "",
    version: "1.0.0",
    text: defaultFusionPolicyText
  },
  pending_restart: false,
  documents: [
    {
      kind: "fusion-policy",
      revision: 0,
      fingerprint: manifest.fingerprints.fusion_policy ?? "",
      parent_fingerprint: null,
      activated_at_utc: "2026-12-16T16:00:00.000Z",
      actor: "repository-baseline",
      reload_class: "hot",
      text: defaultFusionPolicyText
    },
    {
      kind: "runtime",
      revision: 0,
      fingerprint: manifest.fingerprints.runtime ?? "",
      parent_fingerprint: null,
      activated_at_utc: "2026-12-16T16:00:00.000Z",
      actor: "repository-baseline",
      reload_class: "hot",
      text: "runtime_version=1.0.0\nmax_workers=4\n"
    },
    {
      kind: "state-machine",
      revision: 0,
      fingerprint: manifest.fingerprints.state_machine ?? "",
      parent_fingerprint: null,
      activated_at_utc: "2026-12-16T16:00:00.000Z",
      actor: "repository-baseline",
      reload_class: "hot",
      text: defaultStateMachineText
    }
  ],
  audit: []
};

export function fictionalBundleAt(
  at: string,
  fusionPolicyText = defaultFusionPolicyText,
  runtimeConfig: RuntimeConfigResponse = initialRuntimeConfig
): DemoBundle {
  const availableEvidence = explanation.evidence.filter(
    (item) => item.first_seen_at_utc <= at
  );
  const state = availableEvidence.map((item) => item.asserted_state).join("+");
  const projections = fusion.projections
    .map((projection) => projectAt(projection, at, fusionPolicyText))
    .filter((projection): projection is FusionProjection => projection !== null);
  return {
    mode: "snapshot",
    explanation: {
      ...explanation,
      answer: state
        ? `At the requested knowledge time, the derived semantic state is ${state}.`
        : "No observations were available at the requested knowledge time.",
      knowledge_time_utc: at,
      semantic_state: state,
      state_fingerprint:
        at === explanation.knowledge_time_utc ? explanation.state_fingerprint : undefined,
      evidence: availableEvidence
    },
    fusion: {
      projection_type: "derived-field-fusion",
      projections
    },
    manifest,
    runtimeConfig
  };
}

function projectAt(
  projection: FusionProjection,
  at: string,
  policyText: string
): FusionProjection | null {
  const candidates = projection.candidates.filter(
    (candidate) => candidate.first_seen_at_utc <= at
  );
  if (candidates.length === 0) return null;
  const broadcastFirst = policyText.includes(
    "field.issuer_status=BroadcastObservation>FilingObservation"
  );
  const ranked = [...candidates].sort((left, right) => {
    if (projection.field === "issuer_status" && broadcastFirst) {
      if (left.kind === "BroadcastObservation") return -1;
      if (right.kind === "BroadcastObservation") return 1;
    }
    return left.policy_priority - right.policy_priority;
  });
  const selected = ranked[0];
  if (!selected) return null;
  return {
    ...projection,
    as_of_utc: at,
    selected_value: selected.value,
    selected_event_id: selected.event_id,
    candidates: ranked.map((candidate, index) => ({
      ...candidate,
      policy_priority: index
    })),
    conflicting_values: new Set(candidates.map((candidate) => candidate.value)).size > 1
  };
}
