//! Deterministic, knowledge-time replay and semantic state explanations.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use market_radar_domain::{
    CanonicalEvent, DomainError, Fingerprints, ObservationKind, StateAtom, StateTransition,
    Timestamp, encode_fields, json_escape, sha256_hex, state_fingerprint, state_tokens,
};
use market_radar_ontology::{SemanticValidationReport, validate_transition};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateMachine {
    pub fingerprint: String,
    pub mappings: BTreeMap<ObservationKind, StateAtom>,
}

impl StateMachine {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let mut version = None;
        let mut mappings = BTreeMap::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!("state-machine line {} lacks '='", index + 1))
            })?;
            if key == "state_machine_version" {
                if version.replace(value.to_owned()).is_some() {
                    return Err(DomainError("duplicate state-machine version".to_owned()));
                }
                continue;
            }
            let kind = ObservationKind::parse(key)?;
            let atom = StateAtom::parse(value)?;
            if mappings.insert(kind, atom).is_some() {
                return Err(DomainError(format!("duplicate state mapping: {key}")));
            }
        }
        if version.is_none() || mappings.is_empty() {
            return Err(DomainError(
                "state-machine version and mappings are required".to_owned(),
            ));
        }
        Ok(Self {
            fingerprint: format!("sha256:{}", sha256_hex(text.as_bytes())),
            mappings,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityState {
    pub subject_id: String,
    pub atoms: BTreeSet<StateAtom>,
    pub as_of_utc: Timestamp,
    pub fingerprint: String,
}

#[derive(Debug, Clone)]
pub struct ReplayResult {
    pub as_of_utc: Timestamp,
    pub states: BTreeMap<String, EntityState>,
    pub transitions: Vec<StateTransition>,
    pub validation_reports: Vec<SemanticValidationReport>,
    pub closing_fingerprint: String,
}

impl ReplayResult {
    #[must_use]
    pub fn states_json(&self) -> String {
        let states = self
            .states
            .values()
            .map(|state| {
                format!(
                    "{{\"subject_id\":\"{}\",\"semantic_state\":\"{}\",\"as_of_utc\":\"{}\",\"fingerprint\":\"{}\"}}",
                    json_escape(&state.subject_id),
                    state_tokens(&state.atoms),
                    state.as_of_utc,
                    state.fingerprint
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"projection_type\":\"derived-semantic-state\",\"as_of_utc\":\"{}\",\"closing_fingerprint\":\"{}\",\"states\":[{}]}}\n",
            self.as_of_utc, self.closing_fingerprint, states
        )
    }

    #[must_use]
    pub fn explanation_json(&self, subject_id: &str, events: &[CanonicalEvent]) -> Option<String> {
        let state = self.states.get(subject_id)?;
        let event_by_id = events
            .iter()
            .map(|event| (event.event_id.as_str(), event))
            .collect::<BTreeMap<_, _>>();
        let evidence = self
            .transitions
            .iter()
            .filter(|transition| transition.subject_id == subject_id)
            .filter_map(|transition| {
                event_by_id
                    .get(transition.evidence_event_id.as_str())
                    .map(|event| (transition, *event))
            })
            .map(|(transition, event)| {
                let receipts = event
                    .receipt_ids
                    .iter()
                    .map(|value| format!("\"{value}\""))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    concat!(
                        "{{\"transition_id\":\"{}\",\"asserted_state\":\"{}\",",
                        "\"event_id\":\"{}\",\"observation_kind\":\"{}\",",
                        "\"source_url\":\"{}\",\"first_seen_at_utc\":\"{}\",",
                        "\"receipt_ids\":[{}]}}"
                    ),
                    transition.transition_id,
                    transition.asserted_atom.token(),
                    event.event_id,
                    event.kind.token(),
                    json_escape(&event.source_url),
                    event.first_seen_at_utc,
                    receipts
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        Some(format!(
            concat!(
                "{{\"answer_type\":\"why-semantic-state\",",
                "\"answer\":\"At the requested knowledge time, the derived semantic state is {}.\",",
                "\"subject_id\":\"{}\",\"knowledge_time_utc\":\"{}\",",
                "\"semantic_state\":\"{}\",\"state_fingerprint\":\"{}\",",
                "\"evidence\":[{}],",
                "\"limitations\":[\"A derived projection is not proof that a source assertion is true.\",",
                "\"The Rust validator covers the typed vertical-slice subset; full SHACL validation remains a CI gate.\"]}}\n"
            ),
            state_tokens(&state.atoms),
            json_escape(subject_id),
            self.as_of_utc,
            state_tokens(&state.atoms),
            state.fingerprint,
            evidence
        ))
    }
}

pub fn replay_parallel(
    events: &[CanonicalEvent],
    machine: &StateMachine,
    fingerprints: &Fingerprints,
    as_of_utc: &Timestamp,
    max_workers: usize,
) -> Result<ReplayResult, DomainError> {
    if max_workers == 0 || max_workers > 32 {
        return Err(DomainError(
            "replay worker count exceeds reviewed bounds".to_owned(),
        ));
    }
    let mut groups = BTreeMap::<String, Vec<CanonicalEvent>>::new();
    for event in events {
        if &event.first_seen_at_utc <= as_of_utc {
            groups
                .entry(event.subject_id.clone())
                .or_default()
                .push(event.clone());
        }
    }
    for group in groups.values_mut() {
        group.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));
    }
    let groups = Arc::new(groups.into_iter().collect::<Vec<_>>());
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(groups.len()));
    let workers = max_workers.min(groups.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some((subject, entity_events)) = groups.get(index) else {
                        break;
                    };
                    let result =
                        replay_entity(subject, entity_events, machine, fingerprints, as_of_utc);
                    results
                        .lock()
                        .expect("replay result mutex poisoned")
                        .push(result);
                }
            });
        }
    });
    let results = results
        .into_inner()
        .map_err(|_| DomainError("replay result mutex was poisoned".to_owned()))?;
    let mut states = BTreeMap::new();
    let mut transitions = Vec::new();
    let mut validation_reports = Vec::new();
    for result in results {
        let (state, mut entity_transitions, mut reports) = result?;
        states.insert(state.subject_id.clone(), state);
        transitions.append(&mut entity_transitions);
        validation_reports.append(&mut reports);
    }
    transitions.sort_by(|left, right| {
        (
            &left.transitioned_at_utc,
            &left.subject_id,
            &left.transition_id,
        )
            .cmp(&(
                &right.transitioned_at_utc,
                &right.subject_id,
                &right.transition_id,
            ))
    });
    validation_reports.sort_by(|left, right| left.target_id.cmp(&right.target_id));
    let mut closing_bytes = Vec::new();
    for state in states.values() {
        closing_bytes.extend_from_slice(&encode_fields(&[
            &state.subject_id,
            &state_tokens(&state.atoms),
            &state.fingerprint,
        ]));
    }
    Ok(ReplayResult {
        as_of_utc: as_of_utc.clone(),
        states,
        transitions,
        validation_reports,
        closing_fingerprint: format!("sha256:{}", sha256_hex(&closing_bytes)),
    })
}

fn replay_entity(
    subject: &str,
    events: &[CanonicalEvent],
    machine: &StateMachine,
    fingerprints: &Fingerprints,
    as_of_utc: &Timestamp,
) -> Result<
    (
        EntityState,
        Vec<StateTransition>,
        Vec<SemanticValidationReport>,
    ),
    DomainError,
> {
    let mut atoms = BTreeSet::new();
    let mut transitions = Vec::new();
    let mut reports = Vec::new();
    for event in events {
        let atom = machine.mappings.get(&event.kind).copied().ok_or_else(|| {
            DomainError(format!(
                "state machine has no mapping for {}",
                event.kind.token()
            ))
        })?;
        if atoms.contains(&atom) {
            continue;
        }
        let mut lineage = fingerprints.clone();
        lineage.insert_sha256(
            "state_machine",
            machine.fingerprint.trim_start_matches("sha256:"),
        );
        let transition = StateTransition::new(
            subject.to_owned(),
            atoms.clone(),
            atom,
            event.event_id.clone(),
            event.first_seen_at_utc.clone(),
            lineage,
        );
        let report = validate_transition(&transition, event, atom);
        if !report.conforms() {
            return Err(DomainError(format!(
                "semantic state transition failed validation: {}",
                transition.transition_id
            )));
        }
        atoms = transition.resulting.clone();
        transitions.push(transition);
        reports.push(report);
    }
    let fingerprint = state_fingerprint(subject, &atoms);
    Ok((
        EntityState {
            subject_id: subject.to_owned(),
            atoms,
            as_of_utc: as_of_utc.clone(),
            fingerprint,
        },
        transitions,
        reports,
    ))
}

#[cfg(test)]
mod tests {
    use market_radar_domain::{EventDraft, sha256_hex};

    use super::*;

    fn fingerprints() -> Fingerprints {
        let mut value = Fingerprints::default();
        for name in ["schema", "ontology", "shapes", "configuration", "code"] {
            value.insert_sha256(name, sha256_hex(name.as_bytes()));
        }
        value
    }

    fn event(kind: ObservationKind, second: u64) -> CanonicalEvent {
        CanonicalEvent::from_draft(
            EventDraft {
                kind,
                subject_id: "issuer:ASTER".to_owned(),
                occurred_at_utc: None,
                published_at_utc: None,
                source_sequence: second,
                source_url: format!("https://source-{second}.example.invalid/item"),
                measure: "signal".to_owned(),
                value: second.to_string(),
            },
            format!("sha256:{}", sha256_hex(format!("raw-{second}").as_bytes())),
            format!(
                "sha256:{}",
                sha256_hex(format!("receipt-{second}").as_bytes())
            ),
            Timestamp::parse(&format!("2026-12-16T14:30:{second:02}Z")).unwrap(),
            fingerprints(),
        )
    }

    #[test]
    fn replay_is_knowledge_time_scoped_and_semantically_validated() {
        let machine = StateMachine::parse(concat!(
            "state_machine_version=1.0.0\n",
            "TradeObservation=market-observed\n",
            "FilingObservation=filing-evidence-available\n",
            "BroadcastObservation=attention-observed\n"
        ))
        .unwrap();
        let result = replay_parallel(
            &[
                event(ObservationKind::Filing, 2),
                event(ObservationKind::Trade, 1),
                event(ObservationKind::Broadcast, 3),
            ],
            &machine,
            &fingerprints(),
            &Timestamp::parse("2026-12-16T14:30:02Z").unwrap(),
            3,
        )
        .unwrap();
        assert_eq!(result.transitions.len(), 2);
        assert!(
            result.states["issuer:ASTER"]
                .atoms
                .contains(&StateAtom::FilingEvidenceAvailable)
        );
        assert!(
            !result.states["issuer:ASTER"]
                .atoms
                .contains(&StateAtom::AttentionObserved)
        );
        assert!(
            result
                .validation_reports
                .iter()
                .all(SemanticValidationReport::conforms)
        );
    }
}
