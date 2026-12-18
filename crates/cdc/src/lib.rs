//! Supervised, cursor-based change capture for the fictional always-on source.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use market_radar_archive::{LocalArchive, StorageTierCounts};
use market_radar_config::{number as config_number, parse_exact_config, required};
use market_radar_domain::{
    CanonicalEvent, ChangeEnvelope, ChangeOperation, DomainError, Fingerprints, ObservationKind,
    SourceCheckpoint, Timestamp, json_escape, sha256_hex,
};
use market_radar_intake::{FixtureIntake, IntakeRequest};

const STREAM_MAGIC: &str = "MARKET-RADAR-CDC-FICTIONAL/1";
const SESSION_MAGIC: &str = "MARKET-RADAR-FICTIONAL-SESSION/1";
static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FictionalInstrument {
    pub issuer_id: String,
    pub security_id: String,
    pub listing_id: String,
    pub symbol: String,
    pub company_name: String,
    pub security_name: String,
    pub venue: String,
    pub sector: String,
    pub industry: String,
    pub base_price_micros: u64,
    pub drift_basis_points: i64,
    pub volatility_basis_points: u64,
    pub spread_basis_points: u64,
    pub base_volume: u64,
    pub halt_start_step: Option<usize>,
    pub halt_end_step: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FictionalMarketSession {
    pub session_date: String,
    pub start_time_utc: String,
    pub points: usize,
    pub interval_seconds: u64,
    pub seed: u64,
    pub instruments: Vec<FictionalInstrument>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdcConfig {
    pub version: String,
    pub enabled: bool,
    pub connector_id: String,
    pub source_id: String,
    pub source_url: String,
    pub fixture_path: PathBuf,
    pub poll_interval_ms: u64,
    pub caught_up_poll_interval_ms: u64,
    pub max_batch_records: usize,
    pub hot_retention_days: u32,
    pub warm_retention_days: u32,
    pub cold_after_days: u32,
    pub storage_format: String,
    pub compression: String,
    pub configuration_fingerprint: String,
    pub market_session: Option<FictionalMarketSession>,
}

impl CdcConfig {
    pub fn load(repo_root: &Path) -> Result<Self, DomainError> {
        let text = fs::read_to_string(repo_root.join("config/v2-ingestion.conf"))?;
        Self::parse(repo_root, &text)
    }

    pub fn parse(repo_root: &Path, text: &str) -> Result<Self, DomainError> {
        let values = parse_exact_config(
            text,
            &[
                "ingestion_version",
                "fictional.enabled",
                "connector_id",
                "source_id",
                "source_url",
                "fixture_path",
                "poll_interval_ms",
                "caught_up_poll_interval_ms",
                "max_batch_records",
                "hot_retention_days",
                "warm_retention_days",
                "cold_after_days",
                "storage_format",
                "compression",
            ],
            "ingestion",
        )?;
        let value = |key: &str| required(&values, key);
        let number = |key: &str| config_number::<u64>(&values, key);
        let enabled = match value("fictional.enabled")? {
            "true" => true,
            "false" => false,
            other => {
                return Err(DomainError(format!(
                    "fictional.enabled must be true or false, found {other}"
                )));
            }
        };
        let connector_id = safe_identifier(value("connector_id")?, "connector_id")?;
        let source_id = safe_identifier(value("source_id")?, "source_id")?;
        let source_url = value("source_url")?.to_owned();
        if !is_fictional_url(&source_url) {
            return Err(DomainError(
                "automated source URL must use HTTPS on .example.invalid".to_owned(),
            ));
        }
        let fixture_relative = PathBuf::from(value("fixture_path")?);
        if fixture_relative.is_absolute()
            || fixture_relative.components().any(|component| {
                !matches!(component, Component::Normal(_))
                    || matches!(component, Component::ParentDir | Component::RootDir)
            })
        {
            return Err(DomainError(
                "fixture path must be repository-relative".to_owned(),
            ));
        }
        let fixture_path = repo_root.join(fixture_relative);
        if !fixture_path.is_file() {
            return Err(DomainError(format!(
                "automated fixture is missing: {}",
                fixture_path.display()
            )));
        }
        let poll_interval_ms = number("poll_interval_ms")?;
        let caught_up_poll_interval_ms = number("caught_up_poll_interval_ms")?;
        let max_batch_records = usize::try_from(number("max_batch_records")?)
            .map_err(|error| DomainError(format!("batch size is unsupported: {error}")))?;
        let hot_retention_days = u32::try_from(number("hot_retention_days")?)
            .map_err(|error| DomainError(format!("hot retention is unsupported: {error}")))?;
        let warm_retention_days = u32::try_from(number("warm_retention_days")?)
            .map_err(|error| DomainError(format!("warm retention is unsupported: {error}")))?;
        let cold_after_days = u32::try_from(number("cold_after_days")?)
            .map_err(|error| DomainError(format!("cold threshold is unsupported: {error}")))?;
        if !(250..=60_000).contains(&poll_interval_ms)
            || !(poll_interval_ms..=300_000).contains(&caught_up_poll_interval_ms)
            || !(1..=10_000).contains(&max_batch_records)
            || !(1..=30).contains(&hot_retention_days)
            || warm_retention_days < hot_retention_days
            || warm_retention_days > 3_650
            || cold_after_days > 3_650
        {
            return Err(DomainError(
                "ingestion cadence, batch, or tier thresholds exceed reviewed bounds".to_owned(),
            ));
        }
        let storage_format = value("storage_format")?.to_owned();
        let compression = value("compression")?.to_owned();
        if storage_format != "mrcdc-v1" || compression != "mrlzss-v1" {
            return Err(DomainError(
                "this dependency-free milestone requires mrcdc-v1 with mrlzss-v1 replay packs"
                    .to_owned(),
            ));
        }
        let source_definition_sha256 = sha256_hex(&fs::read(&fixture_path)?);
        let mut config = Self {
            version: value("ingestion_version")?.to_owned(),
            enabled,
            connector_id,
            source_id,
            source_url,
            fixture_path,
            poll_interval_ms,
            caught_up_poll_interval_ms,
            max_batch_records,
            hot_retention_days,
            warm_retention_days,
            cold_after_days,
            storage_format,
            compression,
            configuration_fingerprint: format!(
                "sha256:{}",
                sha256_hex(&market_radar_domain::encode_fields(&[
                    text,
                    &source_definition_sha256,
                ]))
            ),
            market_session: None,
        };
        let parsed = parse_stream_document(&config)?;
        config.market_session = parsed.market_session;
        Ok(config)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StreamRecord {
    cursor: u64,
    source_event_at_utc: Timestamp,
    kind: ObservationKind,
    subject_id: String,
    field: String,
    value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedStream {
    records: Vec<StreamRecord>,
    market_session: Option<FictionalMarketSession>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CycleReport {
    pub starting_cursor: u64,
    pub committed_cursor: u64,
    pub accepted_changes: usize,
    pub duplicate_changes: usize,
    pub available_records: usize,
}

#[derive(Debug, Clone)]
struct CdcStatus {
    state: &'static str,
    committed_cursor: u64,
    available_records: usize,
    cycles: u64,
    accepted_changes: u64,
    duplicate_changes: u64,
    gap_errors: u64,
    error_count: u64,
    last_checkpoint_id: Option<String>,
    last_receipt_id: Option<String>,
    last_success_at_utc: Option<Timestamp>,
    last_error: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct CdcIndex {
    committed_prior: BTreeMap<(String, String), String>,
    change_ids: BTreeSet<String>,
}

#[derive(Debug, Clone)]
pub struct CdcSupervisor {
    config: CdcConfig,
    archive: LocalArchive,
    intake: FixtureIntake,
    fingerprints: Fingerprints,
    status: Arc<RwLock<CdcStatus>>,
    tier_counts: Arc<RwLock<StorageTierCounts>>,
    events: Arc<RwLock<BTreeMap<String, CanonicalEvent>>>,
    event_generation: Arc<AtomicU64>,
    index: Arc<Mutex<CdcIndex>>,
    cycle_guard: Arc<Mutex<()>>,
    started: Arc<AtomicBool>,
    stop_requested: Arc<AtomicBool>,
    last_lifecycle_date: Arc<RwLock<Option<String>>>,
}

impl CdcSupervisor {
    pub fn new(
        config: CdcConfig,
        archive: LocalArchive,
        intake: FixtureIntake,
        fingerprints: Fingerprints,
    ) -> Result<Self, DomainError> {
        let available_records = parse_stream(&config)?.len();
        let checkpoint = archive.read_source_checkpoint(&config.connector_id)?;
        let committed_cursor = checkpoint.as_ref().map_or(0, |value| value.source_cursor);
        if let Some(checkpoint) = &checkpoint {
            validate_checkpoint(checkpoint, &config)?;
        }
        let mut envelopes = archive.read_change_envelopes()?;
        envelopes.sort_by(|left, right| {
            (left.source_cursor, &left.change_id).cmp(&(right.source_cursor, &right.change_id))
        });
        let mut index = CdcIndex::default();
        for envelope in envelopes {
            index.change_ids.insert(envelope.change_id);
            if envelope.source_cursor <= committed_cursor {
                index.committed_prior.insert(
                    (envelope.subject_id, envelope.field),
                    envelope.after_event_id,
                );
            }
        }
        let mut events = BTreeMap::<String, CanonicalEvent>::new();
        for event in archive.read_intake_events()? {
            if let Some(existing) = events.get_mut(&event.event_id) {
                existing.merge_receipt(&event)?;
            } else {
                events.insert(event.event_id.clone(), event);
            }
        }
        let event_generation = events.len() as u64;
        let tier_counts = archive.storage_tier_counts()?;
        Ok(Self {
            config,
            archive,
            intake,
            fingerprints,
            status: Arc::new(RwLock::new(CdcStatus {
                state: if committed_cursor as usize >= available_records {
                    "caught-up"
                } else {
                    "ready"
                },
                committed_cursor,
                available_records,
                cycles: 0,
                accepted_changes: 0,
                duplicate_changes: 0,
                gap_errors: 0,
                error_count: 0,
                last_checkpoint_id: checkpoint.as_ref().map(|value| value.checkpoint_id.clone()),
                last_receipt_id: None,
                last_success_at_utc: checkpoint.map(|value| value.committed_at_utc),
                last_error: None,
            })),
            tier_counts: Arc::new(RwLock::new(tier_counts)),
            events: Arc::new(RwLock::new(events)),
            event_generation: Arc::new(AtomicU64::new(event_generation)),
            index: Arc::new(Mutex::new(index)),
            cycle_guard: Arc::new(Mutex::new(())),
            started: Arc::new(AtomicBool::new(false)),
            stop_requested: Arc::new(AtomicBool::new(false)),
            last_lifecycle_date: Arc::new(RwLock::new(None)),
        })
    }

    #[must_use]
    pub fn config(&self) -> &CdcConfig {
        &self.config
    }

    pub fn run_cycle(&self) -> Result<CycleReport, DomainError> {
        match self.run_cycle_inner(None) {
            Ok(report) => Ok(report),
            Err(error) => {
                if let Ok(mut status) = self.status.write() {
                    status.state = "degraded";
                    status.error_count += 1;
                    if error.0.contains("gap") || error.0.contains("cursor") {
                        status.gap_errors += 1;
                    }
                    status.last_error = Some(error.0.clone());
                }
                Err(error)
            }
        }
    }

    pub fn start(&self) -> Result<(), DomainError> {
        if !self.config.enabled || self.started.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        if let Ok(mut status) = self.status.write() {
            status.state = "starting";
        }
        let supervisor = self.clone();
        self.stop_requested.store(false, Ordering::Release);
        let active_interval = Duration::from_millis(self.config.poll_interval_ms);
        let caught_up_interval = Duration::from_millis(self.config.caught_up_poll_interval_ms);
        let handle = std::thread::Builder::new()
            .name("market-radar-fictional-cdc".to_owned())
            .spawn(move || {
                while !supervisor.stop_requested.load(Ordering::Acquire) {
                    let sleep_for = match supervisor.run_cycle() {
                        Ok(report)
                            if report.committed_cursor as usize >= report.available_records =>
                        {
                            caught_up_interval
                        }
                        _ => active_interval,
                    };
                    std::thread::sleep(sleep_for);
                }
            })
            .map_err(|error| {
                DomainError(format!("failed to start ingestion supervisor: {error}"))
            })?;
        drop(handle);
        Ok(())
    }

    pub fn stop(&self) {
        self.stop_requested.store(true, Ordering::Release);
    }

    pub fn canonical_events_snapshot(&self) -> Result<Vec<CanonicalEvent>, DomainError> {
        let events = self
            .events
            .read()
            .map_err(|_| DomainError("CDC event index lock is poisoned".to_owned()))?;
        let mut selected = events
            .values()
            .filter(|event| event.source_url == self.config.source_url)
            .cloned()
            .collect::<Vec<_>>();
        selected.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));
        Ok(selected)
    }

    #[must_use]
    pub fn canonical_event_generation(&self) -> u64 {
        self.event_generation.load(Ordering::Acquire)
    }

    pub fn summary_json(&self, effective_enabled: bool) -> Result<String, DomainError> {
        let status = self
            .status
            .read()
            .map_err(|_| DomainError("CDC status lock is poisoned".to_owned()))?
            .clone();
        let tiers = *self
            .tier_counts
            .read()
            .map_err(|_| DomainError("storage counter lock is poisoned".to_owned()))?;
        let lag = status
            .available_records
            .saturating_sub(status.committed_cursor as usize);
        Ok(format!(
            concat!(
                "{{\"enabled\":{},\"effective_enabled\":{},\"fictional_only\":true,",
                "\"state\":\"{}\",\"source\":{{\"connector_id\":\"{}\",",
                "\"source_id\":\"{}\",\"source_url\":\"{}\",",
                "\"poll_interval_ms\":{},\"caught_up_poll_interval_ms\":{},",
                "\"max_batch_records\":{}}},",
                "\"cursor\":{{\"committed\":{},\"available\":{},\"lag\":{}}},",
                "\"activity\":{{\"cycles\":{},\"accepted_changes\":{},",
                "\"duplicate_changes\":{},\"gap_errors\":{},\"error_count\":{},",
                "\"last_checkpoint_id\":{},\"last_receipt_id\":{},",
                "\"last_success_at_utc\":{},\"last_error\":{}}},",
                "\"storage\":{{\"format\":\"{}\",\"compression\":\"{}\",",
                "\"partition_clock\":\"server-received-utc\",",
                "\"hot\":{{\"role\":\"current read projection\",\"objects\":{},\"retention_days\":{}}},",
                "\"warm\":{{\"role\":\"canonical replay source\",\"objects\":{},\"retention_days\":{},\"effective_retention_days\":{}}},",
                "\"cold\":{{\"role\":\"immutable archive target\",\"objects\":{},\"after_days\":{}}},",
                "\"checkpoint_history\":{},\"replay_packs\":{}}},",
                "\"configuration_fingerprint\":\"{}\"}}\n"
            ),
            self.config.enabled,
            effective_enabled && self.config.enabled,
            status.state,
            json_escape(&self.config.connector_id),
            json_escape(&self.config.source_id),
            json_escape(&self.config.source_url),
            self.config.poll_interval_ms,
            self.config.caught_up_poll_interval_ms,
            self.config.max_batch_records,
            status.committed_cursor,
            status.available_records,
            lag,
            status.cycles,
            status.accepted_changes,
            status.duplicate_changes,
            status.gap_errors,
            status.error_count,
            json_option(status.last_checkpoint_id.as_deref()),
            json_option(status.last_receipt_id.as_deref()),
            json_option(status.last_success_at_utc.as_ref().map(Timestamp::as_str)),
            json_option(status.last_error.as_deref()),
            self.config.storage_format,
            self.config.compression,
            tiers.hot_objects,
            self.config.hot_retention_days,
            tiers.warm_objects,
            self.config.warm_retention_days,
            self.config
                .warm_retention_days
                .max(self.config.cold_after_days),
            tiers.cold_objects,
            self.config.cold_after_days,
            tiers.checkpoint_history,
            tiers.replay_packs,
            self.config.configuration_fingerprint
        ))
    }

    fn run_cycle_inner(
        &self,
        fail_after_envelopes: Option<usize>,
    ) -> Result<CycleReport, DomainError> {
        let _guard = self
            .cycle_guard
            .lock()
            .map_err(|_| DomainError("CDC cycle lock is poisoned".to_owned()))?;
        let records = parse_stream(&self.config)?;
        let checkpoint = self
            .archive
            .read_source_checkpoint(&self.config.connector_id)?;
        if let Some(checkpoint) = &checkpoint {
            validate_checkpoint(checkpoint, &self.config)?;
        }
        let starting_cursor = checkpoint.as_ref().map_or(0, |value| value.source_cursor);
        let pending = records
            .iter()
            .filter(|record| record.cursor > starting_cursor)
            .take(self.config.max_batch_records)
            .cloned()
            .collect::<Vec<_>>();
        if let Some(first) = pending.first()
            && first.cursor != starting_cursor + 1
        {
            return Err(DomainError(format!(
                "source cursor gap: expected {}, found {}",
                starting_cursor + 1,
                first.cursor
            )));
        }

        if pending.is_empty() {
            let completed_at_utc = Timestamp::now_utc()?;
            self.apply_lifecycle_if_due(&completed_at_utc)?;
            let mut status = self
                .status
                .write()
                .map_err(|_| DomainError("CDC status lock is poisoned".to_owned()))?;
            status.state = "caught-up";
            status.committed_cursor = starting_cursor;
            status.available_records = records.len();
            status.cycles += 1;
            status.last_success_at_utc = Some(completed_at_utc);
            status.last_error = None;
            return Ok(CycleReport {
                starting_cursor,
                committed_cursor: starting_cursor,
                accepted_changes: 0,
                duplicate_changes: 0,
                available_records: records.len(),
            });
        }
        let mut index = self
            .index
            .lock()
            .map_err(|_| DomainError("CDC index lock is poisoned".to_owned()))?;
        let mut prior = index.committed_prior.clone();
        let mut last_envelope = None;
        let mut accepted_changes = 0;
        let mut duplicate_changes = 0;
        let mut affected_entities = BTreeSet::new();
        for record in pending {
            let received_at_utc = Timestamp::now_utc()?;
            let request_id = format!(
                "cdc-{}-{}-{}",
                record.cursor,
                std::process::id(),
                REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let request = IntakeRequest {
                request_id,
                connector_id: self.config.connector_id.clone(),
                source_id: self.config.source_id.clone(),
                source_url: self.config.source_url.clone(),
                path: self.config.fixture_path.clone(),
                received_at_utc: received_at_utc.clone(),
            };
            let outcome = self
                .intake
                .ingest_bytes(&request, &fixture_payload(&self.config, &record))?;
            if outcome.quarantined || outcome.events.len() != 1 {
                return Err(DomainError(format!(
                    "source cursor {} did not produce exactly one conforming observation",
                    record.cursor
                )));
            }
            let event = outcome
                .events
                .first()
                .ok_or_else(|| DomainError("accepted intake event is missing".to_owned()))?
                .clone();
            if event.source_sequence != record.cursor {
                return Err(DomainError(
                    "canonical source cursor changed during intake".to_owned(),
                ));
            }
            let key = (record.subject_id.clone(), record.field.clone());
            let before_event_id = prior.get(&key).cloned();
            let operation = if before_event_id.is_some() {
                ChangeOperation::Update
            } else {
                ChangeOperation::Create
            };
            let committed_at_utc = Timestamp::now_utc()?;
            let envelope = ChangeEnvelope::new(
                operation,
                self.config.connector_id.clone(),
                self.config.source_id.clone(),
                record.cursor,
                record.subject_id.clone(),
                record.field.clone(),
                before_event_id,
                event.event_id.clone(),
                Some(record.source_event_at_utc),
                received_at_utc,
                committed_at_utc,
                outcome.receipt.receipt_id.clone(),
                outcome.raw_object.sha256,
                self.fingerprints.clone(),
            );
            if index.change_ids.contains(&envelope.change_id) {
                duplicate_changes += 1;
            }
            self.archive.write_change_envelope(
                &envelope,
                self.config.hot_retention_days > 0,
                self.config.cold_after_days == 0,
            )?;
            index.change_ids.insert(envelope.change_id.clone());
            affected_entities.insert(event.subject_id.clone());
            {
                let mut events = self
                    .events
                    .write()
                    .map_err(|_| DomainError("CDC event index lock is poisoned".to_owned()))?;
                if let Some(existing) = events.get_mut(&event.event_id) {
                    existing.merge_receipt(&event)?;
                } else {
                    events.insert(event.event_id.clone(), event.clone());
                    self.event_generation.fetch_add(1, Ordering::AcqRel);
                }
            }
            prior.insert(key, event.event_id.clone());
            accepted_changes += 1;
            if fail_after_envelopes == Some(accepted_changes) {
                return Err(DomainError(
                    "injected crash before checkpoint commit".to_owned(),
                ));
            }
            last_envelope = Some(envelope);
        }

        // The compressed pack is a rebuildable warm projection. It is written
        // before the source checkpoint so a crash can never advance the cursor
        // beyond the replay material needed by the UI.
        if accepted_changes > 0 {
            let source_caught_up = last_envelope
                .as_ref()
                .is_some_and(|envelope| envelope.source_cursor as usize >= records.len());
            let mut by_date = BTreeMap::<String, Vec<_>>::new();
            for event in self.canonical_events_snapshot()? {
                by_date
                    .entry(event.first_seen_at_utc.date().to_owned())
                    .or_default()
                    .push(event);
            }
            for (date, events) in by_date {
                if source_caught_up {
                    self.archive.write_replay_pack(&date, &events)?;
                }
                let mut partitions = BTreeMap::<(String, String), Vec<CanonicalEvent>>::new();
                for event in events
                    .into_iter()
                    .filter(|event| affected_entities.contains(&event.subject_id))
                {
                    partitions
                        .entry((event.subject_id.clone(), "market-observation".to_owned()))
                        .or_default()
                        .push(event);
                }
                for ((entity_id, data_type), entity_events) in partitions {
                    self.archive.write_entity_replay_pack(
                        &date,
                        &entity_id,
                        &data_type,
                        &entity_events,
                    )?;
                }
            }
            let counts = self.archive.storage_tier_counts()?;
            *self
                .tier_counts
                .write()
                .map_err(|_| DomainError("storage counter lock is poisoned".to_owned()))? = counts;
        }

        let mut committed_cursor = starting_cursor;
        let mut last_checkpoint_id = checkpoint.map(|value| value.checkpoint_id);
        let mut last_receipt_id = None;
        let committed_at_utc = Timestamp::now_utc()?;
        if let Some(envelope) = last_envelope {
            committed_cursor = envelope.source_cursor;
            last_receipt_id = Some(envelope.receipt_id.clone());
            let checkpoint = SourceCheckpoint::new(
                self.config.connector_id.clone(),
                self.config.source_id.clone(),
                committed_cursor,
                committed_at_utc.clone(),
                envelope.change_id,
                self.config.configuration_fingerprint.clone(),
            );
            self.archive.write_source_checkpoint(&checkpoint)?;
            last_checkpoint_id = Some(checkpoint.checkpoint_id);
            index.committed_prior = prior;
        }
        let state = if committed_cursor as usize >= records.len() {
            "caught-up"
        } else {
            "running"
        };
        if state == "caught-up" {
            self.apply_lifecycle_if_due(&committed_at_utc)?;
        }
        {
            let mut status = self
                .status
                .write()
                .map_err(|_| DomainError("CDC status lock is poisoned".to_owned()))?;
            status.state = state;
            status.committed_cursor = committed_cursor;
            status.available_records = records.len();
            status.cycles += 1;
            status.accepted_changes += accepted_changes as u64;
            status.duplicate_changes += duplicate_changes as u64;
            status.last_checkpoint_id = last_checkpoint_id;
            if last_receipt_id.is_some() {
                status.last_receipt_id = last_receipt_id;
            }
            status.last_success_at_utc = Some(committed_at_utc);
            status.last_error = None;
        }
        Ok(CycleReport {
            starting_cursor,
            committed_cursor,
            accepted_changes,
            duplicate_changes,
            available_records: records.len(),
        })
    }

    fn apply_lifecycle_if_due(&self, ran_at_utc: &Timestamp) -> Result<(), DomainError> {
        let date = ran_at_utc.date();
        {
            let last_date = self
                .last_lifecycle_date
                .read()
                .map_err(|_| DomainError("lifecycle date lock is poisoned".to_owned()))?;
            if last_date.as_deref() == Some(date) {
                return Ok(());
            }
        }
        self.archive.apply_cdc_lifecycle(
            ran_at_utc,
            self.config.hot_retention_days,
            self.config.warm_retention_days,
            self.config.cold_after_days,
        )?;
        let counts = self.archive.storage_tier_counts()?;
        *self
            .tier_counts
            .write()
            .map_err(|_| DomainError("storage counter lock is poisoned".to_owned()))? = counts;
        *self
            .last_lifecycle_date
            .write()
            .map_err(|_| DomainError("lifecycle date lock is poisoned".to_owned()))? =
            Some(date.to_owned());
        Ok(())
    }
}

fn validate_checkpoint(
    checkpoint: &SourceCheckpoint,
    config: &CdcConfig,
) -> Result<(), DomainError> {
    if checkpoint.connector_id != config.connector_id
        || checkpoint.source_id != config.source_id
        || checkpoint.configuration_fingerprint != config.configuration_fingerprint
    {
        return Err(DomainError(
            "checkpoint does not match the active source configuration".to_owned(),
        ));
    }
    Ok(())
}

fn parse_stream(config: &CdcConfig) -> Result<Vec<StreamRecord>, DomainError> {
    let text = fs::read_to_string(&config.fixture_path)?;
    if text.lines().next() == Some(SESSION_MAGIC) {
        return Ok(parse_fictional_session(&text, &config.source_url)?.records);
    }
    Ok(parse_literal_stream(&text, &config.source_url)?.records)
}

fn parse_stream_document(config: &CdcConfig) -> Result<ParsedStream, DomainError> {
    let text = fs::read_to_string(&config.fixture_path)?;
    if text.lines().next() == Some(SESSION_MAGIC) {
        parse_fictional_session(&text, &config.source_url)
    } else {
        parse_literal_stream(&text, &config.source_url)
    }
}

fn parse_literal_stream(text: &str, expected_url: &str) -> Result<ParsedStream, DomainError> {
    let mut lines = text.lines();
    if lines.next() != Some(STREAM_MAGIC) {
        return Err(DomainError("automated stream header is invalid".to_owned()));
    }
    let declared_url = lines
        .next()
        .and_then(|line| line.strip_prefix("source_url="))
        .ok_or_else(|| DomainError("automated stream source URL is missing".to_owned()))?;
    if declared_url != expected_url
        || lines.next() != Some("fictional=true")
        || lines.next() != Some("---")
    {
        return Err(DomainError(
            "automated stream differs from its fictional source contract".to_owned(),
        ));
    }
    let mut records = Vec::new();
    for (index, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields = line.split('|').collect::<Vec<_>>();
        if fields.len() != 7 || fields[6] != "observation" {
            return Err(DomainError(format!(
                "automated stream line {} must be a seven-field observation",
                index + 5
            )));
        }
        if fields
            .iter()
            .any(|field| field.is_empty() || field.len() > 2_048)
        {
            return Err(DomainError(format!(
                "automated stream line {} contains an invalid field",
                index + 5
            )));
        }
        records.push(StreamRecord {
            cursor: fields[0]
                .parse::<u64>()
                .map_err(|error| DomainError(format!("invalid source cursor: {error}")))?,
            source_event_at_utc: Timestamp::parse(fields[1])?,
            kind: ObservationKind::parse(fields[2])?,
            subject_id: fields[3].to_owned(),
            field: fields[4].to_owned(),
            value: fields[5].to_owned(),
        });
    }
    if records.is_empty() {
        return Err(DomainError("automated stream is empty".to_owned()));
    }
    for (index, record) in records.iter().enumerate() {
        let expected = index as u64 + 1;
        if record.cursor != expected {
            return Err(DomainError(format!(
                "source cursor gap: expected {expected}, found {}",
                record.cursor
            )));
        }
    }
    Ok(ParsedStream {
        records,
        market_session: None,
    })
}

fn parse_fictional_session(text: &str, expected_url: &str) -> Result<ParsedStream, DomainError> {
    let mut values = BTreeMap::<String, String>::new();
    let mut instruments = Vec::new();
    for (index, raw_line) in text.lines().enumerate().skip(1) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(|| {
            DomainError(format!("fictional session line {} lacks '='", index + 1))
        })?;
        if key == "instrument" {
            instruments.push(parse_fictional_instrument(value, index + 1)?);
        } else if values.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(DomainError(format!(
                "duplicate fictional session key: {key}"
            )));
        }
    }
    let expected = BTreeSet::from([
        "fictional",
        "interval_seconds",
        "points",
        "seed",
        "session_date",
        "source_url",
        "start_time_utc",
    ]);
    let actual = values.keys().map(String::as_str).collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(DomainError(format!(
            "fictional session keys differ from the reviewed contract: expected {expected:?}, found {actual:?}"
        )));
    }
    let required = |key: &str| {
        values
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| DomainError(format!("missing fictional session key: {key}")))
    };
    if required("fictional")? != "true" || required("source_url")? != expected_url {
        return Err(DomainError(
            "fictional session differs from its source contract".to_owned(),
        ));
    }
    let points = parse_session_number::<usize>(&values, "points")?;
    let interval_seconds = parse_session_number::<u64>(&values, "interval_seconds")?;
    let seed = parse_session_number::<u64>(&values, "seed")?;
    let session_date = required("session_date")?.to_owned();
    let start_time_utc = required("start_time_utc")?.to_owned();
    if !(2..=1_000).contains(&points)
        || interval_seconds == 0
        || interval_seconds > 3_600
        || instruments.is_empty()
        || instruments.len() > 100
    {
        return Err(DomainError(
            "fictional session dimensions exceed reviewed bounds".to_owned(),
        ));
    }
    let session = FictionalMarketSession {
        session_date,
        start_time_utc,
        points,
        interval_seconds,
        seed,
        instruments,
    };
    let records = generate_session_records(&session)?;
    Ok(ParsedStream {
        records,
        market_session: Some(session),
    })
}

fn parse_fictional_instrument(
    value: &str,
    line_number: usize,
) -> Result<FictionalInstrument, DomainError> {
    let fields = value.split('|').collect::<Vec<_>>();
    if fields.len() != 16
        || fields
            .iter()
            .any(|field| field.is_empty() || field.len() > 128)
    {
        return Err(DomainError(format!(
            "fictional session instrument line {line_number} must contain 16 bounded fields"
        )));
    }
    let halt_start_step = parse_optional_step(fields[14])?;
    let halt_end_step = parse_optional_step(fields[15])?;
    if halt_start_step.is_some() != halt_end_step.is_some()
        || halt_start_step
            .zip(halt_end_step)
            .is_some_and(|(start, end)| start > end)
    {
        return Err(DomainError(
            "fictional halt requires an ordered start and end step".to_owned(),
        ));
    }
    let instrument = FictionalInstrument {
        issuer_id: safe_market_identifier(fields[0], "issuer_id")?,
        security_id: safe_market_identifier(fields[1], "security_id")?,
        listing_id: safe_market_identifier(fields[2], "listing_id")?,
        symbol: safe_market_identifier(fields[3], "symbol")?,
        company_name: fields[4].to_owned(),
        security_name: fields[5].to_owned(),
        venue: fields[6].to_owned(),
        sector: fields[7].to_owned(),
        industry: fields[8].to_owned(),
        base_price_micros: parse_field(fields[9], "base price")?,
        drift_basis_points: parse_field(fields[10], "drift")?,
        volatility_basis_points: parse_field(fields[11], "volatility")?,
        spread_basis_points: parse_field(fields[12], "spread")?,
        base_volume: parse_field(fields[13], "base volume")?,
        halt_start_step,
        halt_end_step,
    };
    if instrument.base_price_micros == 0
        || instrument.volatility_basis_points > 500
        || instrument.spread_basis_points == 0
        || instrument.spread_basis_points > 1_000
        || instrument.base_volume == 0
        || instrument.drift_basis_points.unsigned_abs() > 100
    {
        return Err(DomainError(
            "fictional instrument parameters exceed reviewed bounds".to_owned(),
        ));
    }
    Ok(instrument)
}

fn parse_session_number<T>(values: &BTreeMap<String, String>, key: &str) -> Result<T, DomainError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    values
        .get(key)
        .ok_or_else(|| DomainError(format!("missing fictional session key: {key}")))?
        .parse::<T>()
        .map_err(|error| DomainError(format!("invalid fictional session {key}: {error}")))
}

fn parse_field<T>(value: &str, label: &str) -> Result<T, DomainError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    value
        .parse::<T>()
        .map_err(|error| DomainError(format!("invalid fictional instrument {label}: {error}")))
}

fn parse_optional_step(value: &str) -> Result<Option<usize>, DomainError> {
    if value == "none" {
        Ok(None)
    } else {
        value
            .parse::<usize>()
            .map(Some)
            .map_err(|error| DomainError(format!("invalid fictional halt step: {error}")))
    }
}

fn generate_session_records(
    session: &FictionalMarketSession,
) -> Result<Vec<StreamRecord>, DomainError> {
    let start_seconds = parse_time_of_day(&session.start_time_utc)?;
    let mut records = Vec::with_capacity(session.points * session.instruments.len() * 5);
    let mut cursor = 1_u64;
    for (instrument_index, instrument) in session.instruments.iter().enumerate() {
        let mut random = session.seed ^ ((instrument_index as u64 + 1) * 0x9e37_79b9);
        let mut price = instrument.base_price_micros;
        for step in 0..session.points {
            let halted = instrument
                .halt_start_step
                .zip(instrument.halt_end_step)
                .is_some_and(|(start, end)| (start..=end).contains(&step));
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let jitter_scale = i64::try_from(instrument.volatility_basis_points)
                .map_err(|error| DomainError(format!("volatility is unsupported: {error}")))?;
            let jitter = (i64::try_from((random >> 32) % 2_001).unwrap_or(1_000) - 1_000)
                * jitter_scale
                / 1_000;
            if step > 0 && !halted {
                let return_bps = instrument.drift_basis_points + jitter;
                let updated =
                    i128::from(price) * (10_000_i128 + i128::from(return_bps)) / 10_000_i128;
                price = u64::try_from(updated.max(1)).map_err(|error| {
                    DomainError(format!("generated fictional price is unsupported: {error}"))
                })?;
            }
            let half_spread =
                (u128::from(price) * u128::from(instrument.spread_basis_points)).div_ceil(20_000);
            let half_spread = u64::try_from(half_spread)
                .map_err(|error| DomainError(format!("fictional spread is unsupported: {error}")))?
                .max(1);
            let bid = price.saturating_sub(half_spread).max(1);
            let ask = price.saturating_add(half_spread);
            let volume_noise = (random >> 16) % instrument.base_volume.max(2);
            let volume = if halted {
                0
            } else {
                instrument.base_volume / 2 + volume_noise
            };
            let offset = session
                .interval_seconds
                .checked_mul(step as u64)
                .and_then(|value| start_seconds.checked_add(value))
                .ok_or_else(|| DomainError("fictional session time overflow".to_owned()))?;
            let timestamp = timestamp_for_session(&session.session_date, offset)?;
            for (field, value) in [
                ("last_price_usd", format_money(price)),
                ("bid_price_usd", format_money(bid)),
                ("ask_price_usd", format_money(ask)),
                ("volume_shares", volume.to_string()),
                (
                    "market_status",
                    if halted { "halted" } else { "regular" }.to_owned(),
                ),
            ] {
                records.push(StreamRecord {
                    cursor,
                    source_event_at_utc: timestamp.clone(),
                    kind: ObservationKind::Trade,
                    subject_id: instrument.issuer_id.clone(),
                    field: field.to_owned(),
                    value,
                });
                cursor += 1;
            }
        }
    }
    records.sort_by(|left, right| {
        (&left.source_event_at_utc, &left.subject_id, &left.field).cmp(&(
            &right.source_event_at_utc,
            &right.subject_id,
            &right.field,
        ))
    });
    for (index, record) in records.iter_mut().enumerate() {
        record.cursor = index as u64 + 1;
    }
    Ok(records)
}

fn parse_time_of_day(value: &str) -> Result<u64, DomainError> {
    let fields = value.split(':').collect::<Vec<_>>();
    if fields.len() != 3 {
        return Err(DomainError("start_time_utc must be HH:MM:SS".to_owned()));
    }
    let hour = parse_field::<u64>(fields[0], "start hour")?;
    let minute = parse_field::<u64>(fields[1], "start minute")?;
    let second = parse_field::<u64>(fields[2], "start second")?;
    if hour > 23 || minute > 59 || second > 59 {
        return Err(DomainError(
            "start_time_utc is outside valid bounds".to_owned(),
        ));
    }
    Ok(hour * 3_600 + minute * 60 + second)
}

fn timestamp_for_session(date: &str, seconds: u64) -> Result<Timestamp, DomainError> {
    if seconds >= 86_400 {
        return Err(DomainError(
            "fictional session cannot cross a UTC date boundary".to_owned(),
        ));
    }
    Timestamp::parse(&format!(
        "{}T{:02}:{:02}:{:02}Z",
        date,
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    ))
}

fn format_money(micros: u64) -> String {
    format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000)
}

fn safe_market_identifier(value: &str, label: &str) -> Result<String, DomainError> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'-' | b'_' | b'.'))
    {
        return Err(DomainError(format!("unsafe fictional {label}: {value}")));
    }
    Ok(value.to_owned())
}

fn fixture_payload(config: &CdcConfig, record: &StreamRecord) -> Vec<u8> {
    format!(
        concat!(
            "MARKET-RADAR-FICTIONAL/1\nsource_url={}\nfictional=true\n---\n",
            "{}|{}|{}||{}|{}|{}|observation\n"
        ),
        config.source_url,
        record.kind.token(),
        record.subject_id,
        record.source_event_at_utc,
        record.cursor,
        record.field,
        record.value
    )
    .into_bytes()
}

fn safe_identifier(value: &str, label: &str) -> Result<String, DomainError> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(DomainError(format!(
            "{label} must use 1-64 letters, numbers, hyphens, or underscores"
        )));
    }
    Ok(value.to_owned())
}

fn is_fictional_url(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    !host.contains('@') && !host.contains(':') && host.ends_with(".example.invalid")
}

fn json_option(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_owned(),
        |value| format!("\"{}\"", json_escape(value)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use market_radar_intake::IntakeLimits;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temporary_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "market-radar-cdc-{label}-{}-{}",
            std::process::id(),
            TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn configured_supervisor(
        root: &Path,
        archive_root: &Path,
    ) -> Result<CdcSupervisor, DomainError> {
        fs::create_dir_all(root.join("config"))?;
        fs::create_dir_all(root.join("archives/fixtures"))?;
        fs::write(
            root.join("config/v2-ingestion.conf"),
            concat!(
                "ingestion_version=1.1.0\n",
                "fictional.enabled=true\n",
                "connector_id=test-stream\n",
                "source_id=test-stream\n",
                "source_url=https://test.example.invalid/stream\n",
                "fixture_path=archives/fixtures/stream.txt\n",
                "poll_interval_ms=250\n",
                "caught_up_poll_interval_ms=2000\n",
                "max_batch_records=2\n",
                "hot_retention_days=7\n",
                "warm_retention_days=365\n",
                "cold_after_days=365\n",
                "storage_format=mrcdc-v1\n",
                "compression=mrlzss-v1\n"
            ),
        )?;
        fs::write(
            root.join("archives/fixtures/stream.txt"),
            concat!(
                "MARKET-RADAR-CDC-FICTIONAL/1\n",
                "source_url=https://test.example.invalid/stream\n",
                "fictional=true\n---\n",
                "1|2026-12-16T14:30:00Z|TradeObservation|issuer:TEST|last_price_usd|1.00|observation\n",
                "2|2026-12-16T14:30:01Z|TradeObservation|issuer:TEST|last_price_usd|1.01|observation\n",
                "3|2026-12-16T14:30:02Z|TradeObservation|issuer:TEST|last_price_usd|1.02|observation\n"
            ),
        )?;
        let config = CdcConfig::load(root)?;
        let archive = LocalArchive::new(archive_root)?;
        let mut fingerprints = Fingerprints::default();
        for name in [
            "schema",
            "ontology",
            "shapes",
            "configuration",
            "code",
            "runtime",
        ] {
            fingerprints.insert_sha256(name, sha256_hex(name.as_bytes()));
        }
        let intake = FixtureIntake::new(
            archive.clone(),
            IntakeLimits {
                max_bytes: 1_048_576,
                max_records: 100,
                max_workers: 2,
            },
            fingerprints.clone(),
        )?;
        CdcSupervisor::new(config, archive, intake, fingerprints)
    }

    #[test]
    fn cycles_commit_cursor_last_and_resume_without_reprocessing() {
        let root = temporary_root("resume");
        let archive_root = root.join("archive");
        let supervisor = configured_supervisor(&root, &archive_root).unwrap();
        assert_eq!(supervisor.run_cycle().unwrap().committed_cursor, 2);
        assert_eq!(supervisor.run_cycle().unwrap().committed_cursor, 3);
        assert_eq!(supervisor.run_cycle().unwrap().accepted_changes, 0);
        let checkpoint = supervisor
            .archive
            .read_source_checkpoint("test-stream")
            .unwrap()
            .unwrap();
        assert_eq!(checkpoint.source_cursor, 3);
        let counts = supervisor.archive.storage_tier_counts().unwrap();
        assert_eq!((counts.hot_objects, counts.warm_objects), (3, 3));
        // Entity replay is refreshed for each affected batch; the global day
        // checkpoint is sealed only when the source reaches its live edge.
        assert_eq!(counts.replay_packs, 3);

        let restarted = configured_supervisor(&root, &archive_root).unwrap();
        assert_eq!(restarted.run_cycle().unwrap().accepted_changes, 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fictional_session_generation_is_deterministic_bounded_and_halt_aware() {
        let scenario = concat!(
            "MARKET-RADAR-FICTIONAL-SESSION/1\n",
            "source_url=https://test.example.invalid/stream\n",
            "fictional=true\n",
            "session_date=2026-12-17\n",
            "start_time_utc=14:30:00\n",
            "points=3\n",
            "interval_seconds=900\n",
            "seed=42\n",
            "instrument=issuer:TEST|security:TEST|listing:TEST|TSTF|Test Company|Fictional common stock|Fictional Exchange|Industrials|Testing|10000000|2|10|8|1000|1|1\n"
        );
        let first =
            parse_fictional_session(scenario, "https://test.example.invalid/stream").unwrap();
        let second =
            parse_fictional_session(scenario, "https://test.example.invalid/stream").unwrap();
        assert_eq!(first, second);
        assert_eq!(first.records.len(), 15);
        assert_eq!(first.records[0].cursor, 1);
        assert_eq!(first.records[14].cursor, 15);
        assert!(
            first
                .records
                .iter()
                .any(|record| { record.field == "market_status" && record.value == "halted" })
        );
        assert!(
            first
                .records
                .iter()
                .any(|record| { record.field == "volume_shares" && record.value == "0" })
        );
    }

    #[test]
    fn crash_before_checkpoint_preserves_receipt_and_retries_same_change() {
        let root = temporary_root("crash");
        let archive_root = root.join("archive");
        let supervisor = configured_supervisor(&root, &archive_root).unwrap();
        assert!(supervisor.run_cycle_inner(Some(1)).is_err());
        assert!(
            supervisor
                .archive
                .read_source_checkpoint("test-stream")
                .unwrap()
                .is_none()
        );
        let orphan = supervisor.archive.read_change_envelopes().unwrap();
        assert_eq!(orphan.len(), 1);
        supervisor.run_cycle().unwrap();
        let envelopes = supervisor.archive.read_change_envelopes().unwrap();
        assert_eq!(envelopes.len(), 3);
        let unique_change_ids = envelopes
            .iter()
            .map(|envelope| envelope.change_id.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(unique_change_ids.len(), 2);
        assert!(unique_change_ids.iter().any(|change_id| {
            envelopes
                .iter()
                .filter(|envelope| envelope.change_id == **change_id)
                .count()
                == 2
        }));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stream_gap_is_rejected_before_intake() {
        let root = temporary_root("gap");
        let archive_root = root.join("archive");
        let supervisor = configured_supervisor(&root, &archive_root).unwrap();
        let path = root.join("archives/fixtures/stream.txt");
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("2|2026-12-16T14:30:01Z", "4|2026-12-16T14:30:01Z");
        fs::write(path, text).unwrap();
        assert!(supervisor.run_cycle().is_err());
        assert_eq!(
            supervisor
                .archive
                .storage_tier_counts()
                .unwrap()
                .warm_objects,
            0
        );
        fs::remove_dir_all(root).unwrap();
    }
}
