//! Policy-driven, time-scoped fusion of immutable source observations.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};

use market_radar_domain::{
    CanonicalEvent, DomainError, ObservationKind, Timestamp, encode_fields, json_escape, sha256_hex,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FusionPolicy {
    pub policy_id: String,
    pub version: String,
    pub field_priorities: BTreeMap<String, Vec<ObservationKind>>,
}

impl FusionPolicy {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let mut version = None;
        let mut field_priorities = BTreeMap::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!("fusion policy line {} lacks '='", index + 1))
            })?;
            if key == "policy_version" {
                if version.replace(value.to_owned()).is_some() {
                    return Err(DomainError("duplicate fusion policy version".to_owned()));
                }
                continue;
            }
            let measure = key
                .strip_prefix("field.")
                .ok_or_else(|| DomainError(format!("unknown fusion policy key: {key}")))?;
            if measure.is_empty() || field_priorities.contains_key(measure) {
                return Err(DomainError(format!(
                    "invalid or duplicate fusion field: {measure}"
                )));
            }
            let priorities = value
                .split('>')
                .map(ObservationKind::parse)
                .collect::<Result<Vec<_>, _>>()?;
            if priorities.is_empty()
                || priorities.iter().copied().collect::<BTreeSet<_>>().len() != priorities.len()
            {
                return Err(DomainError(format!(
                    "fusion field {measure} has empty or duplicate priorities"
                )));
            }
            field_priorities.insert(measure.to_owned(), priorities);
        }
        let version =
            version.ok_or_else(|| DomainError("fusion policy version missing".to_owned()))?;
        if field_priorities.is_empty() {
            return Err(DomainError("fusion policy contains no fields".to_owned()));
        }
        Ok(Self {
            policy_id: format!("sha256:{}", sha256_hex(text.as_bytes())),
            version,
            field_priorities,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FusionCandidate {
    pub event_id: String,
    pub kind: ObservationKind,
    pub value: String,
    pub source_url: String,
    pub first_seen_at_utc: Timestamp,
    pub priority: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FusedFieldProjection {
    pub projection_id: String,
    pub subject_id: String,
    pub field: String,
    pub selected_value: Option<String>,
    pub selected_event_id: Option<String>,
    pub candidates: Vec<FusionCandidate>,
    pub conflicting_values: bool,
    pub unresolved: bool,
    pub as_of_utc: Timestamp,
    pub policy_id: String,
}

impl FusedFieldProjection {
    #[must_use]
    pub fn to_json(&self) -> String {
        let candidates = self
            .candidates
            .iter()
            .map(|candidate| {
                format!(
                    concat!(
                        "{{\"event_id\":\"{}\",\"kind\":\"{}\",\"value\":\"{}\",",
                        "\"source_url\":\"{}\",\"first_seen_at_utc\":\"{}\",",
                        "\"policy_priority\":{}}}"
                    ),
                    candidate.event_id,
                    candidate.kind.token(),
                    json_escape(&candidate.value),
                    json_escape(&candidate.source_url),
                    candidate.first_seen_at_utc,
                    candidate.priority
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"projection_id\":\"{}\",\"projection_type\":\"derived-best-available\",",
                "\"subject_id\":\"{}\",\"field\":\"{}\",\"selected_value\":{},",
                "\"selected_event_id\":{},\"conflicting_values\":{},\"unresolved\":{},",
                "\"as_of_utc\":\"{}\",\"policy_id\":\"{}\",\"candidates\":[{}]}}"
            ),
            self.projection_id,
            json_escape(&self.subject_id),
            json_escape(&self.field),
            json_option(self.selected_value.as_deref()),
            json_option(self.selected_event_id.as_deref()),
            self.conflicting_values,
            self.unresolved,
            self.as_of_utc,
            self.policy_id,
            candidates
        )
    }
}

pub fn fuse_parallel(
    events: &[CanonicalEvent],
    policy: &FusionPolicy,
    as_of_utc: &Timestamp,
    max_workers: usize,
) -> Result<Vec<FusedFieldProjection>, DomainError> {
    if max_workers == 0 || max_workers > 32 {
        return Err(DomainError(
            "fusion worker count exceeds reviewed bounds".to_owned(),
        ));
    }
    let mut groups = BTreeMap::<(String, String), Vec<&CanonicalEvent>>::new();
    for event in events {
        if &event.first_seen_at_utc <= as_of_utc
            && policy.field_priorities.contains_key(&event.measure)
        {
            groups
                .entry((event.subject_id.clone(), event.measure.clone()))
                .or_default()
                .push(event);
        }
    }
    let groups = groups.into_iter().collect::<Vec<_>>();
    let groups = Arc::new(groups);
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(groups.len()));
    let workers = max_workers.min(groups.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, AtomicOrdering::Relaxed);
                    let Some(((subject, field), candidates)) = groups.get(index) else {
                        break;
                    };
                    let result = fuse_group(subject, field, candidates, policy, as_of_utc);
                    results
                        .lock()
                        .expect("fusion result mutex poisoned")
                        .push(result);
                }
            });
        }
    });
    let mut results = results
        .into_inner()
        .map_err(|_| DomainError("fusion result mutex was poisoned".to_owned()))?;
    results.sort_by(|left, right| {
        (&left.subject_id, &left.field).cmp(&(&right.subject_id, &right.field))
    });
    Ok(results)
}

fn fuse_group(
    subject: &str,
    field: &str,
    events: &[&CanonicalEvent],
    policy: &FusionPolicy,
    as_of_utc: &Timestamp,
) -> FusedFieldProjection {
    let priorities = &policy.field_priorities[field];
    let mut candidates = events
        .iter()
        .filter_map(|event| {
            priorities
                .iter()
                .position(|kind| *kind == event.kind)
                .map(|priority| FusionCandidate {
                    event_id: event.event_id.clone(),
                    kind: event.kind,
                    value: event.value.clone(),
                    source_url: event.source_url.clone(),
                    first_seen_at_utc: event.first_seen_at_utc.clone(),
                    priority,
                })
        })
        .collect::<Vec<_>>();
    candidates.sort_by(candidate_order);
    let distinct_values = candidates
        .iter()
        .map(|candidate| candidate.value.as_str())
        .collect::<BTreeSet<_>>();
    let conflicting_values = distinct_values.len() > 1;
    let unresolved = candidates.first().is_some_and(|first| {
        candidates.get(1).is_some_and(|second| {
            first.priority == second.priority
                && first.first_seen_at_utc == second.first_seen_at_utc
                && first.value != second.value
        })
    });
    let winner = if unresolved { None } else { candidates.first() };
    let selected_value = winner.map(|candidate| candidate.value.clone());
    let selected_event_id = winner.map(|candidate| candidate.event_id.clone());
    let identity = encode_fields(&[
        subject,
        field,
        selected_value.as_deref().unwrap_or(""),
        selected_event_id.as_deref().unwrap_or(""),
        as_of_utc.as_str(),
        &policy.policy_id,
        &candidates
            .iter()
            .map(|candidate| candidate.event_id.as_str())
            .collect::<Vec<_>>()
            .join(","),
    ]);
    FusedFieldProjection {
        projection_id: format!("sha256:{}", sha256_hex(&identity)),
        subject_id: subject.to_owned(),
        field: field.to_owned(),
        selected_value,
        selected_event_id,
        candidates,
        conflicting_values,
        unresolved,
        as_of_utc: as_of_utc.clone(),
        policy_id: policy.policy_id.clone(),
    }
}

fn candidate_order(left: &FusionCandidate, right: &FusionCandidate) -> Ordering {
    left.priority
        .cmp(&right.priority)
        .then_with(|| right.first_seen_at_utc.cmp(&left.first_seen_at_utc))
        .then_with(|| left.event_id.cmp(&right.event_id))
}

fn json_option(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_owned(),
        |value| format!("\"{}\"", json_escape(value)),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use market_radar_domain::{EventDraft, Fingerprints, sha256_hex};

    use super::*;

    fn event(kind: ObservationKind, value: &str, second: u64) -> CanonicalEvent {
        let mut fingerprints = Fingerprints::default();
        for name in ["schema", "ontology", "shapes", "configuration", "code"] {
            fingerprints.insert_sha256(name, sha256_hex(name.as_bytes()));
        }
        CanonicalEvent::from_draft(
            EventDraft {
                kind,
                subject_id: "issuer:ASTER".to_owned(),
                occurred_at_utc: None,
                published_at_utc: None,
                source_sequence: second,
                source_url: format!("https://source-{second}.example.invalid/item"),
                measure: "issuer_status".to_owned(),
                value: value.to_owned(),
            },
            format!("sha256:{}", sha256_hex(format!("raw-{second}").as_bytes())),
            format!(
                "sha256:{}",
                sha256_hex(format!("receipt-{second}").as_bytes())
            ),
            Timestamp::parse(&format!("2026-12-16T14:30:{second:02}Z")).unwrap(),
            fingerprints,
        )
    }

    #[test]
    fn policy_prefers_filing_but_preserves_conflict_and_candidates() {
        let policy = FusionPolicy::parse(
            "policy_version=1.0.0\nfield.issuer_status=FilingObservation>BroadcastObservation\n",
        )
        .unwrap();
        let projections = fuse_parallel(
            &[
                event(ObservationKind::Broadcast, "rumored-pause", 1),
                event(ObservationKind::Filing, "operating", 2),
            ],
            &policy,
            &Timestamp::parse("2026-12-16T15:00:00Z").unwrap(),
            2,
        )
        .unwrap();
        assert_eq!(projections[0].selected_value.as_deref(), Some("operating"));
        assert!(projections[0].conflicting_values);
        assert!(!projections[0].unresolved);
        assert_eq!(projections[0].candidates.len(), 2);
    }

    #[test]
    fn parallel_fusion_load_matches_sequential_arbitration() {
        let policy = FusionPolicy::parse(
            "policy_version=1.0.0\nfield.issuer_status=FilingObservation>BroadcastObservation\n",
        )
        .unwrap();
        let mut events = Vec::with_capacity(4_000);
        for entity in 0..2_000 {
            let subject = format!("issuer:LOAD-{entity:05}");
            events.push(event_for(
                &subject,
                ObservationKind::Broadcast,
                "rumored-pause",
                1,
            ));
            events.push(event_for(&subject, ObservationKind::Filing, "operating", 2));
        }
        events.reverse();
        let cutoff = Timestamp::parse("2026-12-16T15:00:00Z").unwrap();
        let started = Instant::now();
        let sequential = fuse_parallel(&events, &policy, &cutoff, 1).unwrap();
        let parallel = fuse_parallel(&events, &policy, &cutoff, 8).unwrap();
        assert_eq!(sequential, parallel);
        assert_eq!(parallel.len(), 2_000);
        assert!(parallel.iter().all(|projection| {
            projection.selected_value.as_deref() == Some("operating")
                && projection.conflicting_values
                && !projection.unresolved
        }));
        assert!(started.elapsed().as_secs() < 30);
    }

    fn event_for(subject: &str, kind: ObservationKind, value: &str, second: u64) -> CanonicalEvent {
        let mut value_event = event(kind, value, second);
        value_event.subject_id = subject.to_owned();
        let draft = EventDraft {
            kind: value_event.kind,
            subject_id: value_event.subject_id.clone(),
            occurred_at_utc: value_event.occurred_at_utc.clone(),
            published_at_utc: value_event.published_at_utc.clone(),
            source_sequence: value_event.source_sequence,
            source_url: value_event.source_url.clone(),
            measure: value_event.measure.clone(),
            value: value_event.value.clone(),
        };
        value_event.event_id = format!("sha256:{}", sha256_hex(&draft.identity_bytes()));
        value_event
    }
}
