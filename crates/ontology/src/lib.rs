//! Executable operational checks for the vertical slice's OWL/SHACL contract.
//!
//! This is intentionally identified as a typed SHACL subset. It validates the
//! concrete records used by the first slice and fingerprints the complete SHACL
//! file, but it does not claim to be a general RDF or SHACL engine.

use market_radar_domain::{
    CanonicalEvent, CheckStatus, ObservationKind, QualityCheck, StateAtom, StateTransition,
    is_sha256_identifier, json_escape, sha256_hex,
};

pub const VALIDATOR_ID: &str = "market-radar-rust-typed-shacl-subset/0.1.0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticValidationReport {
    pub report_id: String,
    pub target_id: String,
    pub validator_id: String,
    pub checks: Vec<QualityCheck>,
}

impl SemanticValidationReport {
    #[must_use]
    pub fn new(target_id: String, checks: Vec<QualityCheck>) -> Self {
        let mut canonical = target_id.clone();
        canonical.push_str(VALIDATOR_ID);
        for check in &checks {
            canonical.push_str(&check.control_id);
            canonical.push_str(check.status.token());
            canonical.push_str(&check.message);
        }
        Self {
            report_id: format!("sha256:{}", sha256_hex(canonical.as_bytes())),
            target_id,
            validator_id: VALIDATOR_ID.to_owned(),
            checks,
        }
    }

    #[must_use]
    pub fn conforms(&self) -> bool {
        self.checks
            .iter()
            .all(|check| check.status == CheckStatus::Pass)
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let checks = self
            .checks
            .iter()
            .map(|check| {
                format!(
                    "{{\"control_id\":\"{}\",\"status\":\"{}\",\"message\":\"{}\"}}",
                    json_escape(&check.control_id),
                    check.status.token(),
                    json_escape(&check.message)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"report_id\":\"{}\",\"target_id\":\"{}\",\"validator_id\":\"{}\",\"conforms\":{},\"checks\":[{}]}}\n",
            self.report_id,
            json_escape(&self.target_id),
            self.validator_id,
            self.conforms(),
            checks
        )
    }
}

#[must_use]
pub fn validate_event(event: &CanonicalEvent) -> SemanticValidationReport {
    let checks = vec![
        check(
            "MR-SEM-INGEST-001",
            is_sha256_identifier(&event.event_id),
            "canonical event has a content-addressed identity",
            "canonical event identity is not a lowercase SHA-256 identifier",
        ),
        check(
            "MR-SEM-INGEST-002",
            !event.subject_id.trim().is_empty(),
            "observation identifies its subject",
            "observation subject is missing",
        ),
        check(
            "MR-SEM-INGEST-003",
            !event.receipt_ids.is_empty() && !event.source_artifact_ids.is_empty(),
            "observation preserves receipt and source-artifact lineage",
            "observation is missing receipt or source-artifact lineage",
        ),
        check(
            "MR-SEM-INGEST-004",
            event.received_at_utc == event.first_seen_at_utc,
            "fixture knowledge time is its first receipt time",
            "fixture knowledge time differs from its first receipt time",
        ),
        check(
            "MR-SEM-INGEST-005",
            event
                .published_at_utc
                .as_ref()
                .is_none_or(|published| published <= &event.received_at_utc),
            "publication time is not after receipt time",
            "publication time is after receipt time",
        ),
        check(
            "MR-SEM-INGEST-006",
            event.fingerprints.contains_required(&[
                "schema",
                "ontology",
                "shapes",
                "configuration",
                "code",
            ]),
            "observation carries required semantic and implementation lineage",
            "observation is missing required fingerprints",
        ),
    ];
    SemanticValidationReport::new(event.event_id.clone(), checks)
}

#[must_use]
pub fn allowed_state_for(kind: ObservationKind) -> StateAtom {
    match kind {
        ObservationKind::Trade => StateAtom::MarketObserved,
        ObservationKind::Filing => StateAtom::FilingEvidenceAvailable,
        ObservationKind::Broadcast => StateAtom::AttentionObserved,
    }
}

#[must_use]
pub fn validate_transition(
    transition: &StateTransition,
    evidence: &CanonicalEvent,
    configured_atom: StateAtom,
) -> SemanticValidationReport {
    let additions = transition
        .resulting
        .difference(&transition.prior)
        .copied()
        .collect::<Vec<_>>();
    let removals = transition
        .prior
        .difference(&transition.resulting)
        .copied()
        .collect::<Vec<_>>();
    let checks = vec![
        check(
            "MR-SEM-STATE-001",
            transition.subject_id == evidence.subject_id,
            "transition and evidence identify the same entity",
            "transition subject differs from evidence subject",
        ),
        check(
            "MR-SEM-STATE-002",
            transition.evidence_event_id == evidence.event_id,
            "transition cites its generating event",
            "transition evidence identity is inconsistent",
        ),
        check(
            "MR-SEM-STATE-003",
            transition.transitioned_at_utc == evidence.first_seen_at_utc,
            "transition is released at evidence knowledge time",
            "transition time could introduce look-ahead",
        ),
        check(
            "MR-SEM-STATE-004",
            removals.is_empty() && additions == [transition.asserted_atom],
            "transition adds exactly one declared semantic state atom",
            "transition removes state or adds an undeclared set of atoms",
        ),
        check(
            "MR-SEM-STATE-005",
            configured_atom == transition.asserted_atom
                && allowed_state_for(evidence.kind) == configured_atom,
            "configured transition is permitted by the ontology contract",
            "configured state mapping is not semantically permitted for this evidence kind",
        ),
        check(
            "MR-SEM-STATE-006",
            transition.identity_is_valid(),
            "transition fingerprint matches its complete content",
            "transition fingerprint does not match its content",
        ),
        check(
            "MR-SEM-STATE-007",
            transition.fingerprints.contains_required(&[
                "code",
                "configuration",
                "ontology",
                "shapes",
                "state_machine",
            ]),
            "transition carries state-machine and implementation lineage",
            "transition is missing required lineage fingerprints",
        ),
    ];
    SemanticValidationReport::new(transition.transition_id.clone(), checks)
}

fn check(control_id: &str, passed: bool, pass_message: &str, fail_message: &str) -> QualityCheck {
    QualityCheck {
        control_id: control_id.to_owned(),
        status: if passed {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        message: if passed { pass_message } else { fail_message }.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use market_radar_domain::{
        EventDraft, Fingerprints, ObservationKind, StateTransition, Timestamp, sha256_hex,
    };

    use super::*;

    fn fingerprints() -> Fingerprints {
        let mut fingerprints = Fingerprints::default();
        for name in [
            "schema",
            "ontology",
            "shapes",
            "configuration",
            "code",
            "state_machine",
        ] {
            fingerprints.insert_sha256(name, sha256_hex(name.as_bytes()));
        }
        fingerprints
    }

    fn event() -> CanonicalEvent {
        CanonicalEvent::from_draft(
            EventDraft {
                kind: ObservationKind::Trade,
                subject_id: "issuer:ASTER".to_owned(),
                occurred_at_utc: Some(Timestamp::parse("2026-12-16T14:30:00Z").unwrap()),
                published_at_utc: None,
                source_sequence: 1,
                source_url: "https://feed.example.invalid/trade".to_owned(),
                measure: "last_price_usd".to_owned(),
                value: "10.00".to_owned(),
            },
            format!("sha256:{}", sha256_hex(b"raw")),
            format!("sha256:{}", sha256_hex(b"receipt")),
            Timestamp::parse("2026-12-16T14:30:01Z").unwrap(),
            fingerprints(),
        )
    }

    #[test]
    fn valid_event_conforms_to_typed_shape_subset() {
        assert!(validate_event(&event()).conforms());
    }

    #[test]
    fn semantic_transition_rejects_unapproved_state_mapping() {
        let event = event();
        let transition = StateTransition::new(
            event.subject_id.clone(),
            BTreeSet::new(),
            StateAtom::AttentionObserved,
            event.event_id.clone(),
            event.first_seen_at_utc.clone(),
            fingerprints(),
        );
        let report = validate_transition(&transition, &event, StateAtom::AttentionObserved);
        assert!(!report.conforms());
        assert!(report.checks.iter().any(|check| {
            check.control_id == "MR-SEM-STATE-005" && check.status == CheckStatus::Fail
        }));
    }
}
