//! Deterministic knowledge-time simulation over the canonical event tape.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use market_radar_domain::{
    CanonicalEvent, DomainError, Fingerprints, Timestamp, encode_fields, json_escape, sha256_hex,
};
use market_radar_replay::{StateMachine, replay_parallel};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulationScenario {
    pub name: String,
    pub seed: u64,
    pub knowledge_cutoff_utc: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulationResult {
    pub scenario_id: String,
    pub scenario_name: String,
    pub seed: u64,
    pub knowledge_cutoff_utc: Timestamp,
    pub released_event_count: usize,
    pub closing_state_fingerprint: String,
    pub result_fingerprint: String,
}

impl SimulationResult {
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"scenario_id\":\"{}\",\"scenario_name\":\"{}\",\"seed\":{},",
                "\"clock\":\"knowledge-time\",\"knowledge_cutoff_utc\":\"{}\",",
                "\"released_event_count\":{},\"closing_state_fingerprint\":\"{}\",",
                "\"result_fingerprint\":\"{}\",\"orders_created\":0}}"
            ),
            self.scenario_id,
            json_escape(&self.scenario_name),
            self.seed,
            self.knowledge_cutoff_utc,
            self.released_event_count,
            self.closing_state_fingerprint,
            self.result_fingerprint
        )
    }
}

pub fn simulate_parallel(
    events: &[CanonicalEvent],
    machine: &StateMachine,
    fingerprints: &Fingerprints,
    scenarios: Vec<SimulationScenario>,
    max_workers: usize,
) -> Result<Vec<SimulationResult>, DomainError> {
    if max_workers == 0 || max_workers > 32 {
        return Err(DomainError(
            "simulation worker count exceeds reviewed bounds".to_owned(),
        ));
    }
    let scenarios = Arc::new(scenarios);
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(scenarios.len()));
    let workers = max_workers.min(scenarios.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(scenario) = scenarios.get(index) else {
                        break;
                    };
                    let result = simulate(events, machine, fingerprints, scenario);
                    results
                        .lock()
                        .expect("simulation result mutex poisoned")
                        .push(result);
                }
            });
        }
    });
    let mut results = results
        .into_inner()
        .map_err(|_| DomainError("simulation result mutex was poisoned".to_owned()))?
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    results.sort_by(|left, right| left.scenario_id.cmp(&right.scenario_id));
    Ok(results)
}

fn simulate(
    events: &[CanonicalEvent],
    machine: &StateMachine,
    fingerprints: &Fingerprints,
    scenario: &SimulationScenario,
) -> Result<SimulationResult, DomainError> {
    let scenario_id = format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            &scenario.name,
            &scenario.seed.to_string(),
            scenario.knowledge_cutoff_utc.as_str(),
            &machine.fingerprint,
        ]))
    );
    let replay = replay_parallel(
        events,
        machine,
        fingerprints,
        &scenario.knowledge_cutoff_utc,
        1,
    )?;
    let released_event_count = events
        .iter()
        .filter(|event| event.first_seen_at_utc <= scenario.knowledge_cutoff_utc)
        .count();
    let result_fingerprint = format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            &scenario_id,
            &released_event_count.to_string(),
            &replay.closing_fingerprint,
        ]))
    );
    Ok(SimulationResult {
        scenario_id,
        scenario_name: scenario.name.clone(),
        seed: scenario.seed,
        knowledge_cutoff_utc: scenario.knowledge_cutoff_utc.clone(),
        released_event_count,
        closing_state_fingerprint: replay.closing_fingerprint,
        result_fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use market_radar_domain::{EventDraft, ObservationKind};

    use super::*;

    #[test]
    fn empty_tape_simulation_is_deterministic_and_creates_no_orders() {
        let machine = StateMachine {
            fingerprint: format!("sha256:{}", sha256_hex(b"machine")),
            mappings: BTreeMap::new(),
        };
        let scenario = SimulationScenario {
            name: "fictional-baseline".to_owned(),
            seed: 42,
            knowledge_cutoff_utc: Timestamp::parse("2026-12-16T16:00:00Z").unwrap(),
        };
        let first = simulate_parallel(
            &[],
            &machine,
            &Fingerprints::default(),
            vec![scenario.clone()],
            2,
        )
        .unwrap();
        let second =
            simulate_parallel(&[], &machine, &Fingerprints::default(), vec![scenario], 2).unwrap();
        assert_eq!(first, second);
        assert!(first[0].to_json().contains("\"orders_created\":0"));
    }

    #[test]
    fn parallel_scenario_load_matches_sequential_results() {
        let machine = StateMachine::parse(concat!(
            "state_machine_version=1.0.0\n",
            "TradeObservation=market-observed\n",
            "FilingObservation=filing-evidence-available\n",
            "BroadcastObservation=attention-observed\n"
        ))
        .unwrap();
        let fingerprints = fingerprints();
        let mut events = Vec::with_capacity(750);
        for entity in 0..250 {
            for (offset, kind) in [
                ObservationKind::Trade,
                ObservationKind::Filing,
                ObservationKind::Broadcast,
            ]
            .into_iter()
            .enumerate()
            {
                events.push(event(entity, offset, kind, &fingerprints));
            }
        }
        let scenarios = (0..24)
            .map(|index| SimulationScenario {
                name: format!("load-scenario-{index:02}"),
                seed: index,
                knowledge_cutoff_utc: Timestamp::parse("2026-12-16T16:00:00Z").unwrap(),
            })
            .collect::<Vec<_>>();
        let started = Instant::now();
        let sequential =
            simulate_parallel(&events, &machine, &fingerprints, scenarios.clone(), 1).unwrap();
        let parallel = simulate_parallel(&events, &machine, &fingerprints, scenarios, 8).unwrap();
        assert_eq!(sequential, parallel);
        assert_eq!(parallel.len(), 24);
        assert!(parallel.iter().all(|result| {
            result.released_event_count == 750 && result.to_json().contains("\"orders_created\":0")
        }));
        assert!(started.elapsed().as_secs() < 30);
    }

    fn fingerprints() -> Fingerprints {
        let mut value = Fingerprints::default();
        for name in ["schema", "ontology", "shapes", "configuration", "code"] {
            value.insert_sha256(name, sha256_hex(name.as_bytes()));
        }
        value
    }

    fn event(
        entity: usize,
        offset: usize,
        kind: ObservationKind,
        fingerprints: &Fingerprints,
    ) -> CanonicalEvent {
        CanonicalEvent::from_draft(
            EventDraft {
                kind,
                subject_id: format!("issuer:SIM-{entity:04}"),
                occurred_at_utc: None,
                published_at_utc: None,
                source_sequence: u64::try_from(offset).unwrap(),
                source_url: format!("https://simulation.example.invalid/{entity}/{offset}"),
                measure: format!("simulation_field_{offset}"),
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
            Timestamp::parse(&format!("2026-12-16T14:30:0{}Z", offset + 1)).unwrap(),
            fingerprints.clone(),
        )
    }
}
