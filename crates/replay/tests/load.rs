use std::collections::BTreeMap;
use std::time::Instant;

use market_radar_domain::{
    CanonicalEvent, EventDraft, Fingerprints, ObservationKind, Timestamp, sha256_hex,
};
use market_radar_replay::{StateMachine, replay_parallel};

#[test]
fn parallel_replay_load_is_deterministic() {
    run_load_case(2_000, 3, 30);
}

#[test]
#[ignore = "deep load/soak test; run with scripts/test-v2-deep.sh"]
fn deep_parallel_replay_load_is_deterministic() {
    run_load_case(40_000, 3, 120);
}

fn run_load_case(entity_count: usize, events_per_entity: usize, generous_seconds: u64) {
    let fingerprints = fingerprints();
    let machine = StateMachine::parse(concat!(
        "state_machine_version=1.0.0\n",
        "TradeObservation=market-observed\n",
        "FilingObservation=filing-evidence-available\n",
        "BroadcastObservation=attention-observed\n"
    ))
    .unwrap();
    let mut events = Vec::with_capacity(entity_count * events_per_entity);
    for entity in 0..entity_count {
        for (offset, kind) in [
            ObservationKind::Trade,
            ObservationKind::Filing,
            ObservationKind::Broadcast,
        ]
        .into_iter()
        .take(events_per_entity)
        .enumerate()
        {
            events.push(event(entity, offset, kind, &fingerprints));
        }
    }
    events.reverse();
    let cutoff = Timestamp::parse("2026-12-16T16:00:00Z").unwrap();
    let started = Instant::now();
    let sequential = replay_parallel(&events, &machine, &fingerprints, &cutoff, 1).unwrap();
    let parallel = replay_parallel(&events, &machine, &fingerprints, &cutoff, 8).unwrap();
    assert_eq!(sequential.closing_fingerprint, parallel.closing_fingerprint);
    assert_eq!(sequential.transitions, parallel.transitions);
    assert_eq!(parallel.states.len(), entity_count);
    assert_eq!(parallel.transitions.len(), entity_count * events_per_entity);
    assert!(
        started.elapsed().as_secs() < generous_seconds,
        "load regression exceeded {generous_seconds} seconds"
    );
}

fn fingerprints() -> Fingerprints {
    let mut fingerprints = Fingerprints(BTreeMap::new());
    for name in ["schema", "ontology", "shapes", "configuration", "code"] {
        fingerprints.insert_sha256(name, sha256_hex(name.as_bytes()));
    }
    fingerprints
}

fn event(
    entity: usize,
    offset: usize,
    kind: ObservationKind,
    fingerprints: &Fingerprints,
) -> CanonicalEvent {
    let subject = format!("issuer:LOAD-{entity:05}");
    let second = offset + 1;
    CanonicalEvent::from_draft(
        EventDraft {
            kind,
            subject_id: subject,
            occurred_at_utc: None,
            published_at_utc: None,
            source_sequence: u64::try_from(second).unwrap(),
            source_url: format!("https://load.example.invalid/{entity}/{offset}"),
            measure: format!("load_measure_{offset}"),
            value: entity.to_string(),
        },
        format!(
            "sha256:{}",
            sha256_hex(format!("raw-{entity}-{offset}").as_bytes())
        ),
        format!(
            "sha256:{}",
            sha256_hex(format!("receipt-{entity}-{offset}").as_bytes())
        ),
        Timestamp::parse(&format!("2026-12-16T14:30:{second:02}Z")).unwrap(),
        fingerprints.clone(),
    )
}
