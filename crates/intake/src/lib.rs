//! Bounded fictional-source intake with receipt-first archival and quarantine.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use market_radar_archive::{LocalArchive, Receipt, StoredObject};
use market_radar_domain::{
    CanonicalEvent, CheckStatus, DomainError, EventDraft, Fingerprints, ObservationKind,
    QualityCheck, QualityReport, Timestamp, encode_fields, sha256_hex,
};
use market_radar_ontology::{SemanticValidationReport, validate_event};

pub const FIXTURE_MAGIC: &str = "MARKET-RADAR-FICTIONAL/1";

#[derive(Debug, Clone)]
pub struct IntakeRequest {
    pub request_id: String,
    pub connector_id: String,
    pub source_id: String,
    pub source_url: String,
    pub path: PathBuf,
    pub received_at_utc: Timestamp,
}

#[derive(Debug, Clone, Copy)]
pub struct IntakeLimits {
    pub max_bytes: usize,
    pub max_records: usize,
    pub max_workers: usize,
}

impl IntakeLimits {
    pub fn validate(self) -> Result<Self, DomainError> {
        if self.max_bytes == 0
            || self.max_bytes > 16 * 1024 * 1024
            || self.max_records == 0
            || self.max_records > 100_000
            || self.max_workers == 0
            || self.max_workers > 32
        {
            return Err(DomainError(
                "intake limits exceed reviewed bounds".to_owned(),
            ));
        }
        Ok(self)
    }
}

#[derive(Debug, Clone)]
pub struct IngestionOutcome {
    pub receipt: Receipt,
    pub raw_object: StoredObject,
    pub quality_report: QualityReport,
    pub semantic_reports: Vec<SemanticValidationReport>,
    pub events: Vec<CanonicalEvent>,
    pub quarantined: bool,
}

#[derive(Debug, Clone)]
pub struct FixtureIntake {
    archive: LocalArchive,
    limits: IntakeLimits,
    fingerprints: Fingerprints,
}

impl FixtureIntake {
    pub fn new(
        archive: LocalArchive,
        limits: IntakeLimits,
        fingerprints: Fingerprints,
    ) -> Result<Self, DomainError> {
        Ok(Self {
            archive,
            limits: limits.validate()?,
            fingerprints,
        })
    }

    pub fn ingest_many(
        &self,
        requests: Vec<IntakeRequest>,
    ) -> Result<Vec<IngestionOutcome>, DomainError> {
        let workers = self.limits.max_workers.min(requests.len().max(1));
        let requests = Arc::new(requests);
        let next = AtomicUsize::new(0);
        let results = Mutex::new(Vec::with_capacity(requests.len()));
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(request) = requests.get(index) else {
                            break;
                        };
                        let result = self.ingest_one(request);
                        results
                            .lock()
                            .expect("result mutex poisoned")
                            .push((index, result));
                    }
                });
            }
        });
        let mut results = results
            .into_inner()
            .map_err(|_| DomainError("intake result mutex was poisoned".to_owned()))?;
        results.sort_by_key(|(index, _)| *index);
        results.into_iter().map(|(_, result)| result).collect()
    }

    pub fn ingest_one(&self, request: &IntakeRequest) -> Result<IngestionOutcome, DomainError> {
        let bytes = read_bounded(&request.path, self.limits.max_bytes)?;
        self.ingest_bytes(request, &bytes)
    }

    pub fn ingest_bytes(
        &self,
        request: &IntakeRequest,
        bytes: &[u8],
    ) -> Result<IngestionOutcome, DomainError> {
        let raw_object =
            self.archive
                .store_raw(&request.received_at_utc, &request.source_id, "mrf", bytes)?;
        let receipt_id = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                &request.request_id,
                &request.connector_id,
                &request.source_id,
                &request.source_url,
                request.received_at_utc.as_str(),
                &raw_object.sha256,
            ]))
        );
        let receipt = Receipt {
            receipt_id: receipt_id.clone(),
            request_id: request.request_id.clone(),
            connector_id: request.connector_id.clone(),
            source_id: request.source_id.clone(),
            source_url: request.source_url.clone(),
            received_at_utc: request.received_at_utc.clone(),
            raw_sha256: raw_object.sha256.clone(),
            raw_uri: raw_object.uri(),
            byte_length: raw_object.byte_length,
            fictional: true,
        };

        // The immutable receipt is deliberately durable before source parsing.
        self.archive.write_receipt(&receipt)?;

        let mut checks = vec![
            quality_check(
                "MR-DATA-001",
                !bytes.is_empty(),
                "received payload is non-empty",
                "received payload is empty",
            ),
            quality_check(
                "MR-DATA-002",
                bytes.len() <= self.limits.max_bytes,
                "received payload is within the configured byte cap",
                "received payload exceeds the configured byte cap",
            ),
            quality_check(
                "MR-SEC-INPUT-001",
                source_url_is_allowed(&request.source_url),
                "source destination is an allowlisted non-resolving fictional host",
                "source destination is outside the fictional connector allowlist",
            ),
        ];

        let parsed = parse_fixture(bytes, request, self.limits.max_records);
        let drafts = match parsed {
            Ok(drafts) => {
                checks.push(quality_check(
                    "MR-DATA-003",
                    true,
                    "fixture syntax, encoding, and declared source are valid",
                    "",
                ));
                checks.push(quality_check(
                    "MR-DATA-004",
                    !drafts.is_empty() && drafts.len() <= self.limits.max_records,
                    "fixture record count is within configured bounds",
                    "fixture record count is outside configured bounds",
                ));
                drafts
            }
            Err(error) => {
                checks.push(quality_check(
                    "MR-DATA-003",
                    false,
                    "",
                    &format!("fixture parse failed: {error}"),
                ));
                Vec::new()
            }
        };

        let artifact_id = format!("sha256:{}", raw_object.sha256);
        let events = drafts
            .into_iter()
            .map(|draft| {
                CanonicalEvent::from_draft(
                    draft,
                    artifact_id.clone(),
                    receipt_id.clone(),
                    request.received_at_utc.clone(),
                    self.fingerprints.clone(),
                )
            })
            .collect::<Vec<_>>();
        let semantic_reports = events.iter().map(validate_event).collect::<Vec<_>>();
        checks.push(quality_check(
            "MR-SEM-INGEST-000",
            !events.is_empty()
                && semantic_reports
                    .iter()
                    .all(SemanticValidationReport::conforms),
            "all canonical observations conform to the typed SHACL subset",
            "one or more canonical observations failed semantic validation",
        ));
        let report = QualityReport::new(receipt_id, checks);
        self.archive
            .write_quality_report(&request.received_at_utc, &request.source_id, &report)?;
        for semantic_report in &semantic_reports {
            self.archive.write_semantic_report(
                request.received_at_utc.date(),
                &semantic_report.report_id,
                &semantic_report.to_json(),
            )?;
        }

        let quarantined = !report.conforms();
        if quarantined {
            self.archive.write_quarantine_marker(
                &request.received_at_utc,
                &request.source_id,
                &receipt.receipt_id,
                &report.report_id,
            )?;
        } else {
            for event in &events {
                self.archive.write_intake_event(
                    &request.received_at_utc,
                    &request.source_id,
                    &receipt.receipt_id,
                    event,
                )?;
            }
        }
        Ok(IngestionOutcome {
            receipt,
            raw_object,
            quality_report: report,
            semantic_reports,
            events: if quarantined { Vec::new() } else { events },
            quarantined,
        })
    }
}

#[derive(Debug, Clone)]
pub struct CanonicalBatch {
    pub events: Vec<CanonicalEvent>,
    pub duplicate_events: usize,
    pub duplicate_receipts: usize,
    pub quarantined_receipts: usize,
}

impl CanonicalBatch {
    pub fn from_outcomes(outcomes: &[IngestionOutcome]) -> Result<Self, DomainError> {
        let mut events = BTreeMap::<String, CanonicalEvent>::new();
        let mut duplicate_events = 0;
        let mut artifact_receipts = BTreeMap::<String, usize>::new();
        let mut quarantined_receipts = 0;
        for outcome in outcomes {
            if outcome.quarantined {
                quarantined_receipts += 1;
                continue;
            }
            *artifact_receipts
                .entry(outcome.raw_object.sha256.clone())
                .or_default() += 1;
            for event in &outcome.events {
                if let Some(existing) = events.get_mut(&event.event_id) {
                    existing.merge_receipt(event)?;
                    duplicate_events += 1;
                } else {
                    events.insert(event.event_id.clone(), event.clone());
                }
            }
        }
        let duplicate_receipts = artifact_receipts
            .values()
            .map(|count| count.saturating_sub(1))
            .sum();
        let mut events = events.into_values().collect::<Vec<_>>();
        events.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));
        Ok(Self {
            events,
            duplicate_events,
            duplicate_receipts,
            quarantined_receipts,
        })
    }
}

fn read_bounded(path: &PathBuf, max_bytes: usize) -> Result<Vec<u8>, DomainError> {
    let file = File::open(path)?;
    let take = u64::try_from(max_bytes)
        .map_err(|error| DomainError(format!("byte cap conversion failed: {error}")))?
        + 1;
    let mut bytes = Vec::new();
    file.take(take).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn parse_fixture(
    bytes: &[u8],
    request: &IntakeRequest,
    max_records: usize,
) -> Result<Vec<EventDraft>, DomainError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| DomainError(format!("fixture is not UTF-8: {error}")))?;
    let mut lines = text.lines();
    if lines.next() != Some(FIXTURE_MAGIC) {
        return Err(DomainError("fixture format header is invalid".to_owned()));
    }
    let declared_url = lines
        .next()
        .and_then(|line| line.strip_prefix("source_url="))
        .ok_or_else(|| DomainError("fixture source URL is missing".to_owned()))?;
    if declared_url != request.source_url {
        return Err(DomainError(
            "fixture source URL differs from request".to_owned(),
        ));
    }
    if lines.next() != Some("fictional=true") || lines.next() != Some("---") {
        return Err(DomainError(
            "fixture must be explicitly fictional".to_owned(),
        ));
    }
    let mut drafts = Vec::new();
    for (line_number, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if drafts.len() >= max_records {
            return Err(DomainError("fixture exceeds record cap".to_owned()));
        }
        let fields = line.split('|').collect::<Vec<_>>();
        if fields.len() != 8 {
            return Err(DomainError(format!(
                "fixture line {} must have eight fields",
                line_number + 5
            )));
        }
        if fields
            .iter()
            .any(|field| field.len() > 2_048 || field.contains('\0'))
        {
            return Err(DomainError(format!(
                "fixture line {} contains an oversized or invalid field",
                line_number + 5
            )));
        }
        let occurred_at_utc = parse_optional_timestamp(fields[2])?;
        let published_at_utc = parse_optional_timestamp(fields[3])?;
        if published_at_utc
            .as_ref()
            .is_some_and(|published| published > &request.received_at_utc)
        {
            return Err(DomainError(format!(
                "fixture line {} was published after receipt",
                line_number + 5
            )));
        }
        drafts.push(EventDraft {
            kind: ObservationKind::parse(fields[0])?,
            subject_id: nonempty(fields[1], "subject")?,
            occurred_at_utc,
            published_at_utc,
            source_sequence: fields[4]
                .parse::<u64>()
                .map_err(|error| DomainError(format!("invalid source sequence: {error}")))?,
            source_url: request.source_url.clone(),
            measure: nonempty(fields[5], "measure")?,
            value: nonempty(fields[6], "value")?,
        });
        if fields[7] != "observation" {
            return Err(DomainError(
                "source intake may emit observations only; claims require derivation".to_owned(),
            ));
        }
    }
    Ok(drafts)
}

fn parse_optional_timestamp(value: &str) -> Result<Option<Timestamp>, DomainError> {
    if value.is_empty() {
        Ok(None)
    } else {
        Timestamp::parse(value).map(Some)
    }
}

fn nonempty(value: &str, label: &str) -> Result<String, DomainError> {
    if value.trim().is_empty() {
        Err(DomainError(format!("{label} is empty")))
    } else {
        Ok(value.to_owned())
    }
}

fn source_url_is_allowed(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    !host.contains('@') && !host.contains(':') && host.ends_with(".example.invalid")
}

fn quality_check(
    control_id: &str,
    passed: bool,
    pass_message: &str,
    fail_message: &str,
) -> QualityCheck {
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
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "market-radar-intake-{label}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn fingerprints() -> Fingerprints {
        let mut value = Fingerprints::default();
        for name in ["schema", "ontology", "shapes", "configuration", "code"] {
            value.insert_sha256(name, sha256_hex(name.as_bytes()));
        }
        value
    }

    #[test]
    fn invalid_source_is_receipted_then_quarantined() {
        let root = temp_root("quarantine");
        let source = root.join("source.mrf");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &source,
            concat!(
                "MARKET-RADAR-FICTIONAL/1\n",
                "source_url=https://evil.example/source\n",
                "fictional=true\n---\n",
                "TradeObservation|issuer:ASTER|2026-12-16T14:30:00Z||1|last_price_usd|10.00|observation\n"
            ),
        )
        .unwrap();
        let archive = LocalArchive::new(root.join("archive")).unwrap();
        let intake = FixtureIntake::new(
            archive,
            IntakeLimits {
                max_bytes: 10_000,
                max_records: 100,
                max_workers: 2,
            },
            fingerprints(),
        )
        .unwrap();
        let outcome = intake
            .ingest_one(&IntakeRequest {
                request_id: "request-1".to_owned(),
                connector_id: "fixture".to_owned(),
                source_id: "hostile".to_owned(),
                source_url: "https://evil.example/source".to_owned(),
                path: source,
                received_at_utc: Timestamp::parse("2026-12-16T14:30:01Z").unwrap(),
            })
            .unwrap();
        assert!(outcome.quarantined);
        assert!(outcome.events.is_empty());
        assert!(root.join("archive/receipts").exists());
        assert!(root.join("archive/quarantine").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn parallel_intake_load_matches_sequential_deduplication() {
        let root = temp_root("parallel-load");
        let source = root.join("source.mrf");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &source,
            concat!(
                "MARKET-RADAR-FICTIONAL/1\n",
                "source_url=https://load.example.invalid/market\n",
                "fictional=true\n---\n",
                "TradeObservation|issuer:LOAD|2026-12-16T14:30:00Z||1|last_price_usd|10.00|observation\n"
            ),
        )
        .unwrap();
        let requests = (0..128)
            .map(|index| IntakeRequest {
                request_id: format!("load-{index:04}"),
                connector_id: "fixture-load".to_owned(),
                source_id: "fictional-load".to_owned(),
                source_url: "https://load.example.invalid/market".to_owned(),
                path: source.clone(),
                received_at_utc: Timestamp::parse("2026-12-16T14:30:01Z").unwrap(),
            })
            .collect::<Vec<_>>();
        let run = |archive_name: &str, workers: usize| {
            let intake = FixtureIntake::new(
                LocalArchive::new(root.join(archive_name)).unwrap(),
                IntakeLimits {
                    max_bytes: 10_000,
                    max_records: 100,
                    max_workers: workers,
                },
                fingerprints(),
            )
            .unwrap();
            let outcomes = intake.ingest_many(requests.clone()).unwrap();
            assert!(outcomes.iter().all(|outcome| !outcome.quarantined));
            CanonicalBatch::from_outcomes(&outcomes).unwrap()
        };
        let sequential = run("sequential", 1);
        let parallel = run("parallel", 8);
        assert_eq!(sequential.events, parallel.events);
        assert_eq!(parallel.events.len(), 1);
        assert_eq!(parallel.duplicate_events, 127);
        assert_eq!(parallel.duplicate_receipts, 127);
        assert_eq!(parallel.quarantined_receipts, 0);
        assert_eq!(parallel.events[0].receipt_ids.len(), 128);
        fs::remove_dir_all(root).unwrap();
    }
}
