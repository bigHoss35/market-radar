use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use market_radar_archive::{LocalArchive, ObjectStore};
use market_radar_connectors::SecurityMasterSnapshot;
use market_radar_domain::{DomainError, Timestamp, json_escape, sha256_hex, utc_date_day_number};

const LATEST_SESSION_INDEX: &str = "runtime/daily-ingestion/latest-session.mrindex";
const PROCESSED_SESSION_INDEX: &str = "runtime/daily-ingestion/processed-session.mrindex";
const LATEST_RESULT_INDEX: &str = "runtime/daily-ingestion/latest-result.mrindex";

const CONFIG_KEYS: [&str; 13] = [
    "daily_ingestion_version",
    "enabled",
    "identity_provider",
    "require_identity_before_recording",
    "identity_max_age_hours",
    "require_all_symbols",
    "automatic_materialization_after_seal",
    "poll_seconds",
    "materialization_retry_minutes",
    "automatic_model_training_permitted",
    "prediction_to_action_permitted",
    "broker_routing_permitted",
    "orders_permitted",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyIngestionConfig {
    pub enabled: bool,
    pub identity_provider: String,
    pub identity_max_age_hours: u32,
    pub poll_seconds: u32,
    pub materialization_retry_minutes: u32,
    pub fingerprint: String,
}

impl DailyIngestionConfig {
    pub fn load(repo_root: &Path) -> Result<Self, DomainError> {
        Self::parse(&fs::read_to_string(
            repo_root.join("config/v2-daily-ingestion.conf"),
        )?)
    }

    pub fn parse(text: &str) -> Result<Self, DomainError> {
        if text.is_empty() || text.len() > 16_384 {
            return Err(DomainError(
                "daily ingestion configuration is outside reviewed byte bounds".to_owned(),
            ));
        }
        let mut values = BTreeMap::<String, String>::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "daily ingestion configuration line {} lacks '='",
                    index + 1
                ))
            })?;
            if key.is_empty() || value.is_empty() {
                return Err(DomainError(format!(
                    "daily ingestion configuration line {} is empty",
                    index + 1
                )));
            }
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!(
                    "duplicate daily ingestion configuration key: {key}"
                )));
            }
        }
        let expected = CONFIG_KEYS.into_iter().collect::<BTreeSet<_>>();
        let actual = values.keys().map(String::as_str).collect::<BTreeSet<_>>();
        if actual != expected {
            let missing = expected.difference(&actual).copied().collect::<Vec<_>>();
            let unknown = actual.difference(&expected).copied().collect::<Vec<_>>();
            return Err(DomainError(format!(
                "daily ingestion configuration keys differ; missing={missing:?} unknown={unknown:?}"
            )));
        }
        let required = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .ok_or_else(|| DomainError(format!("missing daily ingestion value: {key}")))
        };
        if required("daily_ingestion_version")? != "1.0.0" {
            return Err(DomainError(
                "daily_ingestion_version must be exactly 1.0.0".to_owned(),
            ));
        }
        for key in [
            "require_identity_before_recording",
            "require_all_symbols",
            "automatic_materialization_after_seal",
        ] {
            if required(key)? != "true" {
                return Err(DomainError(format!("{key} must remain true")));
            }
        }
        for key in [
            "automatic_model_training_permitted",
            "prediction_to_action_permitted",
            "broker_routing_permitted",
            "orders_permitted",
        ] {
            if required(key)? != "false" {
                return Err(DomainError(format!("{key} must remain false")));
            }
        }
        let enabled = parse_bool(required("enabled")?, "enabled")?;
        let identity_provider = required("identity_provider")?.to_owned();
        if identity_provider != "alpaca-paper-assets" {
            return Err(DomainError(
                "identity_provider must remain alpaca-paper-assets".to_owned(),
            ));
        }
        let identity_max_age_hours = parse_bounded(
            required("identity_max_age_hours")?,
            "identity_max_age_hours",
            1,
            168,
        )?;
        let poll_seconds = parse_bounded(required("poll_seconds")?, "poll_seconds", 1, 60)?;
        let materialization_retry_minutes = parse_bounded(
            required("materialization_retry_minutes")?,
            "materialization_retry_minutes",
            1,
            60,
        )?;
        let canonical = format!(
            concat!(
                "daily_ingestion_version=1.0.0\nenabled={}\n",
                "identity_provider={}\nrequire_identity_before_recording=true\n",
                "identity_max_age_hours={}\nrequire_all_symbols=true\n",
                "automatic_materialization_after_seal=true\npoll_seconds={}\n",
                "materialization_retry_minutes={}\n",
                "automatic_model_training_permitted=false\n",
                "prediction_to_action_permitted=false\n",
                "broker_routing_permitted=false\norders_permitted=false\n"
            ),
            enabled,
            identity_provider,
            identity_max_age_hours,
            poll_seconds,
            materialization_retry_minutes,
        );
        Ok(Self {
            enabled,
            identity_provider,
            identity_max_age_hours,
            poll_seconds,
            materialization_retry_minutes,
            fingerprint: format!("sha256:{}", sha256_hex(canonical.as_bytes())),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IdentityEvidence {
    snapshot_id: String,
    received_at_utc: Timestamp,
    receipt_id: String,
    raw_artifact_id: String,
    symbols: BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
struct IdentityState {
    latest: Option<IdentityEvidence>,
    last_refresh_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityReadinessReport {
    pub ready: bool,
    pub state: &'static str,
    pub reason: String,
    pub snapshot_id: Option<String>,
    pub snapshot_received_at_utc: Option<Timestamp>,
    pub receipt_id: Option<String>,
    pub raw_artifact_id: Option<String>,
    pub missing_symbols: Vec<String>,
    pub age_seconds: Option<u64>,
    pub last_refresh_error: Option<String>,
}

impl IdentityReadinessReport {
    #[must_use]
    pub fn to_json(&self, provider_id: &str, max_age_hours: u32) -> String {
        let missing = self
            .missing_symbols
            .iter()
            .map(|symbol| format!("\"{}\"", json_escape(symbol)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"state\":\"{}\",\"ready\":{},\"reason\":\"{}\",",
                "\"provider_id\":\"{}\",\"snapshot_id\":{},",
                "\"snapshot_received_at_utc\":{},\"receipt_id\":{},",
                "\"raw_artifact_id\":{},\"missing_symbols\":[{}],",
                "\"age_seconds\":{},\"maximum_age_hours\":{},",
                "\"last_refresh_error\":{}}}"
            ),
            self.state,
            self.ready,
            json_escape(&self.reason),
            json_escape(provider_id),
            optional_string(self.snapshot_id.as_deref()),
            optional_timestamp(self.snapshot_received_at_utc.as_ref()),
            optional_string(self.receipt_id.as_deref()),
            optional_string(self.raw_artifact_id.as_deref()),
            missing,
            self.age_seconds
                .map_or_else(|| "null".to_owned(), |age| age.to_string()),
            max_age_hours,
            optional_string(self.last_refresh_error.as_deref()),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCompletion {
    pub session_date: String,
    pub summary_fingerprint: String,
    pub replay_fingerprint: Option<String>,
    pub identity_snapshot_id: Option<String>,
    pub identity_snapshot_received_at_utc: Option<Timestamp>,
}

#[derive(Debug, Clone, Default)]
struct LifecycleState {
    latest_session: Option<SessionCompletion>,
    processed_summary_fingerprint: Option<String>,
    materialization_state: &'static str,
    last_materialization_id: Option<String>,
    last_materialized_at_utc: Option<Timestamp>,
    feature_rows: usize,
    matured_labels: usize,
    last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyIngestionOperationsSnapshot {
    pub enabled: bool,
    pub scheduler_running: bool,
    pub configuration_fingerprint: String,
    pub last_session_date: Option<String>,
    pub last_summary_fingerprint: Option<String>,
    pub last_replay_fingerprint: Option<String>,
    pub materialization_state: String,
    pub last_materialization_id: Option<String>,
    pub last_materialized_at_utc: Option<Timestamp>,
    pub feature_rows: usize,
    pub matured_labels: usize,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DailyIngestionCoordinator {
    archive: LocalArchive,
    config: DailyIngestionConfig,
    identity: Arc<RwLock<IdentityState>>,
    lifecycle: Arc<Mutex<LifecycleState>>,
    scheduler_started: Arc<AtomicBool>,
}

impl DailyIngestionCoordinator {
    pub fn load(
        repo_root: &Path,
        archive: LocalArchive,
        snapshots: &[SecurityMasterSnapshot],
    ) -> Result<Self, DomainError> {
        let config = DailyIngestionConfig::load(repo_root)?;
        let coordinator = Self {
            archive: archive.clone(),
            config,
            identity: Arc::new(RwLock::new(IdentityState::default())),
            lifecycle: Arc::new(Mutex::new(load_lifecycle(&archive)?)),
            scheduler_started: Arc::new(AtomicBool::new(false)),
        };
        for snapshot in snapshots {
            coordinator.observe_identity_snapshot(snapshot)?;
        }
        Ok(coordinator)
    }

    pub fn observe_identity_snapshot(
        &self,
        snapshot: &SecurityMasterSnapshot,
    ) -> Result<(), DomainError> {
        if snapshot.provider_id != self.config.identity_provider {
            return Ok(());
        }
        let symbols = snapshot
            .entries
            .iter()
            .filter(|entry| !entry.asset_id.is_empty() && entry.asset_class == "us_equity")
            .map(|entry| entry.symbol.to_ascii_uppercase())
            .collect::<BTreeSet<_>>();
        let evidence = IdentityEvidence {
            snapshot_id: snapshot.snapshot_id.clone(),
            received_at_utc: snapshot.received_at_utc.clone(),
            receipt_id: snapshot.receipt_id.clone(),
            raw_artifact_id: snapshot.raw_artifact_id.clone(),
            symbols,
        };
        let mut identity = self
            .identity
            .write()
            .map_err(|_| DomainError("daily ingestion identity lock is poisoned".to_owned()))?;
        if identity.latest.as_ref().is_none_or(|current| {
            (&evidence.received_at_utc, &evidence.snapshot_id)
                > (&current.received_at_utc, &current.snapshot_id)
        }) {
            identity.latest = Some(evidence);
        }
        identity.last_refresh_error = None;
        Ok(())
    }

    pub fn record_identity_refresh_failure(&self, message: &str) {
        if let Ok(mut identity) = self.identity.write() {
            identity.last_refresh_error = Some(message.to_owned());
        }
    }

    pub fn identity_readiness(
        &self,
        symbols: &[String],
        now: &Timestamp,
    ) -> Result<IdentityReadinessReport, DomainError> {
        let identity = self
            .identity
            .read()
            .map_err(|_| DomainError("daily ingestion identity lock is poisoned".to_owned()))?
            .clone();
        let Some(snapshot) = identity.latest else {
            return Ok(IdentityReadinessReport {
                ready: false,
                state: if self.config.enabled {
                    "waiting-for-identity"
                } else {
                    "disabled"
                },
                reason: if self.config.enabled {
                    "A committed Alpaca asset snapshot is required before observation can start."
                        .to_owned()
                } else {
                    "The daily ingestion coordinator is disabled by policy.".to_owned()
                },
                snapshot_id: None,
                snapshot_received_at_utc: None,
                receipt_id: None,
                raw_artifact_id: None,
                missing_symbols: symbols.to_vec(),
                age_seconds: None,
                last_refresh_error: identity.last_refresh_error,
            });
        };
        let now_micros = timestamp_micros(now)?;
        let received_micros = timestamp_micros(&snapshot.received_at_utc)?;
        let age_micros = now_micros - received_micros;
        let age_seconds = u64::try_from(age_micros.max(0) / 1_000_000)
            .map_err(|error| DomainError(format!("identity age is invalid: {error}")))?;
        let missing_symbols = symbols
            .iter()
            .filter(|symbol| !snapshot.symbols.contains(&symbol.to_ascii_uppercase()))
            .cloned()
            .collect::<Vec<_>>();
        let maximum_age_seconds = u64::from(self.config.identity_max_age_hours) * 3_600;
        let (ready, state, reason) = if !self.config.enabled {
            (
                false,
                "disabled",
                "The daily ingestion coordinator is disabled by policy.".to_owned(),
            )
        } else if age_micros < 0 {
            (
                false,
                "future-identity-snapshot",
                "The newest identity snapshot is timestamped after the coordinator clock."
                    .to_owned(),
            )
        } else if age_seconds > maximum_age_seconds {
            (
                false,
                "stale-identity",
                format!(
                    "The newest identity snapshot is older than the reviewed {} hour limit.",
                    self.config.identity_max_age_hours
                ),
            )
        } else if !missing_symbols.is_empty() {
            (
                false,
                "missing-symbol-identity",
                format!(
                    "The committed identity snapshot does not cover {} configured symbol(s).",
                    missing_symbols.len()
                ),
            )
        } else {
            (
                true,
                "ready",
                "Identity evidence is committed, fresh, and covers every configured symbol."
                    .to_owned(),
            )
        };
        Ok(IdentityReadinessReport {
            ready,
            state,
            reason,
            snapshot_id: Some(snapshot.snapshot_id),
            snapshot_received_at_utc: Some(snapshot.received_at_utc),
            receipt_id: Some(snapshot.receipt_id),
            raw_artifact_id: Some(snapshot.raw_artifact_id),
            missing_symbols,
            age_seconds: Some(age_seconds),
            last_refresh_error: identity.last_refresh_error,
        })
    }

    #[must_use]
    pub fn identity_json(&self, report: &IdentityReadinessReport) -> String {
        report.to_json(
            &self.config.identity_provider,
            self.config.identity_max_age_hours,
        )
    }

    pub fn notify_session_completion(
        &self,
        completion: SessionCompletion,
    ) -> Result<(), DomainError> {
        persist_session_completion(&self.archive, &completion)?;
        let mut lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| DomainError("daily ingestion lifecycle lock is poisoned".to_owned()))?;
        lifecycle.materialization_state = if completion.replay_fingerprint.is_some() {
            "awaiting-materialization"
        } else {
            "no-observations"
        };
        lifecycle.latest_session = Some(completion);
        lifecycle.last_error = None;
        Ok(())
    }

    pub fn pending_session(&self) -> Result<Option<SessionCompletion>, DomainError> {
        let lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| DomainError("daily ingestion lifecycle lock is poisoned".to_owned()))?;
        Ok(lifecycle.latest_session.clone().filter(|session| {
            lifecycle.processed_summary_fingerprint.as_deref()
                != Some(session.summary_fingerprint.as_str())
        }))
    }

    pub fn record_materialization(
        &self,
        session: &SessionCompletion,
        materialization_id: Option<&str>,
        feature_rows: usize,
        matured_labels: usize,
        status: &'static str,
    ) -> Result<(), DomainError> {
        let completed_at = Timestamp::now_utc()?;
        let audit = format!(
            concat!(
                "{{\"schema_version\":\"daily-ingestion-audit-v1\",",
                "\"session_date\":\"{}\",\"completed_at_utc\":\"{}\",",
                "\"status\":\"{}\",\"session_summary_fingerprint\":\"{}\",",
                "\"replay_fingerprint\":{},\"identity_snapshot_id\":{},",
                "\"identity_snapshot_received_at_utc\":{},",
                "\"materialization_id\":{},\"feature_rows\":{},",
                "\"matured_labels\":{},\"configuration_fingerprint\":\"{}\",",
                "\"automatic_model_training_permitted\":false,",
                "\"prediction_to_action_permitted\":false,",
                "\"broker_routing_permitted\":false,\"orders_permitted\":false}}\n"
            ),
            session.session_date,
            completed_at,
            status,
            session.summary_fingerprint,
            optional_string(session.replay_fingerprint.as_deref()),
            optional_string(session.identity_snapshot_id.as_deref()),
            optional_timestamp(session.identity_snapshot_received_at_utc.as_ref()),
            optional_string(materialization_id),
            feature_rows,
            matured_labels,
            self.config.fingerprint,
        );
        let audit_fingerprint = format!("sha256:{}", sha256_hex(audit.as_bytes()));
        let path = PathBuf::from(format!(
            "audits/daily-ingestion/session_date={}/{}.json",
            session.session_date,
            audit_fingerprint.trim_start_matches("sha256:")
        ));
        self.archive
            .put_immutable_object(&path, audit.as_bytes(), "application/json", 1)?;
        self.archive.replace_index(
            Path::new("audits/daily-ingestion/latest.mrindex"),
            format!("{}\n", path.to_string_lossy()).as_bytes(),
        )?;
        persist_result(
            &self.archive,
            session,
            materialization_id,
            feature_rows,
            matured_labels,
            status,
            &completed_at,
        )?;
        // This is the commit marker. Keep it last so a crash can only cause an
        // idempotent retry, never a falsely completed handoff with no result.
        persist_processed_session(&self.archive, &session.summary_fingerprint)?;
        let mut lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| DomainError("daily ingestion lifecycle lock is poisoned".to_owned()))?;
        lifecycle.processed_summary_fingerprint = Some(session.summary_fingerprint.clone());
        lifecycle.materialization_state = status;
        lifecycle.last_materialization_id = materialization_id.map(str::to_owned);
        lifecycle.last_materialized_at_utc = Some(completed_at);
        lifecycle.feature_rows = feature_rows;
        lifecycle.matured_labels = matured_labels;
        lifecycle.last_error = None;
        Ok(())
    }

    pub fn record_materialization_failure(&self, message: &str) {
        if let Ok(mut lifecycle) = self.lifecycle.lock() {
            lifecycle.materialization_state = "retry-scheduled";
            lifecycle.last_error = Some(message.to_owned());
        }
    }

    pub fn start_scheduler(&self) -> bool {
        self.config.enabled && !self.scheduler_started.swap(true, Ordering::AcqRel)
    }

    pub fn reset_scheduler(&self) {
        self.scheduler_started.store(false, Ordering::Release);
    }

    #[must_use]
    pub fn poll_seconds(&self) -> u32 {
        self.config.poll_seconds
    }

    #[must_use]
    pub fn retry_seconds(&self) -> u64 {
        u64::from(self.config.materialization_retry_minutes) * 60
    }

    pub fn health_json(&self, symbols: &[String], editable: bool) -> Result<String, DomainError> {
        let now = Timestamp::now_utc()?;
        let identity = self.identity_readiness(symbols, &now)?;
        let lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| DomainError("daily ingestion lifecycle lock is poisoned".to_owned()))?
            .clone();
        let state = if !self.config.enabled {
            "disabled"
        } else if !identity.ready {
            identity.state
        } else if lifecycle.materialization_state == "retry-scheduled" {
            "materialization-retry"
        } else if lifecycle.materialization_state == "awaiting-materialization" {
            "materializing"
        } else {
            "ready-for-session"
        };
        let latest_session = lifecycle.latest_session.as_ref();
        Ok(format!(
            concat!(
                "{{\"schema_version\":\"daily-ingestion-coordinator-v1\",",
                "\"enabled\":{},\"editable\":{},\"scheduler_running\":{},",
                "\"state\":\"{}\",\"evaluated_at_utc\":\"{}\",",
                "\"timestamp_resolution\":\"microsecond\",",
                "\"configuration_fingerprint\":\"{}\",\"identity\":{},",
                "\"session\":{{\"last_session_date\":{},",
                "\"last_summary_fingerprint\":{},\"last_replay_fingerprint\":{},",
                "\"materialization_state\":\"{}\",",
                "\"last_materialization_id\":{},\"last_materialized_at_utc\":{},",
                "\"feature_rows\":{},\"matured_labels\":{},\"last_error\":{}}},",
                "\"controls\":{{\"identity_before_observation\":true,",
                "\"automatic_sealing\":true,\"automatic_materialization\":true,",
                "\"automatic_model_training_permitted\":false,",
                "\"prediction_to_action_permitted\":false,",
                "\"broker_routing_permitted\":false,\"orders_permitted\":false}}}}\n"
            ),
            self.config.enabled,
            editable,
            self.scheduler_started.load(Ordering::Acquire),
            state,
            now,
            self.config.fingerprint,
            identity.to_json(
                &self.config.identity_provider,
                self.config.identity_max_age_hours,
            ),
            optional_string(latest_session.map(|session| session.session_date.as_str())),
            optional_string(latest_session.map(|session| session.summary_fingerprint.as_str()),),
            optional_string(
                latest_session.and_then(|session| session.replay_fingerprint.as_deref()),
            ),
            lifecycle.materialization_state,
            optional_string(lifecycle.last_materialization_id.as_deref()),
            optional_timestamp(lifecycle.last_materialized_at_utc.as_ref()),
            lifecycle.feature_rows,
            lifecycle.matured_labels,
            optional_string(lifecycle.last_error.as_deref()),
        ))
    }

    pub fn operations_snapshot(&self) -> Result<DailyIngestionOperationsSnapshot, DomainError> {
        let lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| DomainError("daily ingestion lifecycle lock is poisoned".to_owned()))?
            .clone();
        let latest = lifecycle.latest_session.as_ref();
        Ok(DailyIngestionOperationsSnapshot {
            enabled: self.config.enabled,
            scheduler_running: self.scheduler_started.load(Ordering::Acquire),
            configuration_fingerprint: self.config.fingerprint.clone(),
            last_session_date: latest.map(|session| session.session_date.clone()),
            last_summary_fingerprint: latest.map(|session| session.summary_fingerprint.clone()),
            last_replay_fingerprint: latest.and_then(|session| session.replay_fingerprint.clone()),
            materialization_state: lifecycle.materialization_state.to_owned(),
            last_materialization_id: lifecycle.last_materialization_id,
            last_materialized_at_utc: lifecycle.last_materialized_at_utc,
            feature_rows: lifecycle.feature_rows,
            matured_labels: lifecycle.matured_labels,
            last_error: lifecycle.last_error,
        })
    }
}

fn persist_session_completion(
    archive: &LocalArchive,
    completion: &SessionCompletion,
) -> Result<(), DomainError> {
    archive.replace_index(
        Path::new(LATEST_SESSION_INDEX),
        format!(
            concat!(
                "MARKET-RADAR-DAILY-SESSION/1\n",
                "session_date={}\nsummary_fingerprint={}\nreplay_fingerprint={}\n",
                "identity_snapshot_id={}\nidentity_snapshot_received_at_utc={}\n"
            ),
            completion.session_date,
            completion.summary_fingerprint,
            completion.replay_fingerprint.as_deref().unwrap_or("none"),
            completion.identity_snapshot_id.as_deref().unwrap_or("none"),
            completion
                .identity_snapshot_received_at_utc
                .as_ref()
                .map_or("none", Timestamp::as_str),
        )
        .as_bytes(),
    )
}

fn persist_processed_session(archive: &LocalArchive, fingerprint: &str) -> Result<(), DomainError> {
    archive.replace_index(
        Path::new(PROCESSED_SESSION_INDEX),
        format!("{fingerprint}\n").as_bytes(),
    )
}

#[allow(clippy::too_many_arguments)]
fn persist_result(
    archive: &LocalArchive,
    session: &SessionCompletion,
    materialization_id: Option<&str>,
    feature_rows: usize,
    matured_labels: usize,
    status: &str,
    completed_at: &Timestamp,
) -> Result<(), DomainError> {
    archive.replace_index(
        Path::new(LATEST_RESULT_INDEX),
        format!(
            concat!(
                "MARKET-RADAR-DAILY-RESULT/1\nsummary_fingerprint={}\nstatus={}\n",
                "materialization_id={}\ncompleted_at_utc={}\nfeature_rows={}\n",
                "matured_labels={}\n"
            ),
            session.summary_fingerprint,
            status,
            materialization_id.unwrap_or("none"),
            completed_at,
            feature_rows,
            matured_labels,
        )
        .as_bytes(),
    )
}

fn load_lifecycle(archive: &LocalArchive) -> Result<LifecycleState, DomainError> {
    let latest_session = archive
        .get_object(Path::new(LATEST_SESSION_INDEX))?
        .map(|bytes| parse_session_completion(&bytes))
        .transpose()?;
    let processed_summary_fingerprint = archive
        .get_object(Path::new(PROCESSED_SESSION_INDEX))?
        .map(|bytes| parse_single_fingerprint(&bytes, "processed daily session"))
        .transpose()?;
    let mut state = LifecycleState {
        latest_session,
        processed_summary_fingerprint,
        materialization_state: "waiting-for-session",
        ..LifecycleState::default()
    };
    if let Some(bytes) = archive.get_object(Path::new(LATEST_RESULT_INDEX))? {
        let fields = parse_checkpoint(&bytes, "MARKET-RADAR-DAILY-RESULT/1")?;
        state.materialization_state = leak_state(required_field(&fields, "status")?)?;
        state.last_materialization_id = optional_fingerprint_field(&fields, "materialization_id")?;
        state.last_materialized_at_utc = optional_field(&fields, "completed_at_utc")
            .map(|value| Timestamp::parse(&value))
            .transpose()?;
        state.feature_rows = parse_usize(required_field(&fields, "feature_rows")?, "feature_rows")?;
        state.matured_labels =
            parse_usize(required_field(&fields, "matured_labels")?, "matured_labels")?;
    } else if state.latest_session.is_some() {
        state.materialization_state = "awaiting-materialization";
    }
    Ok(state)
}

fn parse_session_completion(bytes: &[u8]) -> Result<SessionCompletion, DomainError> {
    let fields = parse_checkpoint(bytes, "MARKET-RADAR-DAILY-SESSION/1")?;
    Ok(SessionCompletion {
        session_date: required_field(&fields, "session_date")?.to_owned(),
        summary_fingerprint: validate_fingerprint(required_field(&fields, "summary_fingerprint")?)?,
        replay_fingerprint: optional_fingerprint_field(&fields, "replay_fingerprint")?,
        identity_snapshot_id: optional_fingerprint_field(&fields, "identity_snapshot_id")?,
        identity_snapshot_received_at_utc: optional_field(
            &fields,
            "identity_snapshot_received_at_utc",
        )
        .map(|value| Timestamp::parse(&value))
        .transpose()?,
    })
}

fn parse_checkpoint(
    bytes: &[u8],
    expected_header: &str,
) -> Result<BTreeMap<String, String>, DomainError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| DomainError("daily ingestion checkpoint is not UTF-8".to_owned()))?;
    let mut lines = text.lines();
    if lines.next() != Some(expected_header) {
        return Err(DomainError(
            "daily ingestion checkpoint header is invalid".to_owned(),
        ));
    }
    let mut fields = BTreeMap::new();
    for line in lines {
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| DomainError("daily ingestion checkpoint field is invalid".to_owned()))?;
        if fields.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(DomainError(
                "daily ingestion checkpoint field is duplicated".to_owned(),
            ));
        }
    }
    Ok(fields)
}

fn required_field<'a>(
    fields: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str, DomainError> {
    fields
        .get(key)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| DomainError(format!("daily ingestion checkpoint lacks {key}")))
}

fn optional_field(fields: &BTreeMap<String, String>, key: &str) -> Option<String> {
    fields
        .get(key)
        .filter(|value| value.as_str() != "none")
        .cloned()
}

fn optional_fingerprint_field(
    fields: &BTreeMap<String, String>,
    key: &str,
) -> Result<Option<String>, DomainError> {
    optional_field(fields, key)
        .map(|value| validate_fingerprint(&value))
        .transpose()
}

fn parse_single_fingerprint(bytes: &[u8], label: &str) -> Result<String, DomainError> {
    let value = std::str::from_utf8(bytes)
        .map_err(|_| DomainError(format!("{label} fingerprint is not UTF-8")))?
        .trim();
    validate_fingerprint(value)
}

fn validate_fingerprint(value: &str) -> Result<String, DomainError> {
    if value.len() == 71
        && value.starts_with("sha256:")
        && value[7..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(value.to_owned())
    } else {
        Err(DomainError(
            "daily ingestion fingerprint is invalid".to_owned(),
        ))
    }
}

fn timestamp_micros(timestamp: &Timestamp) -> Result<i128, DomainError> {
    let value = timestamp.as_str();
    let days = i128::from(utc_date_day_number(timestamp.date())?);
    let hour = value[11..13]
        .parse::<i128>()
        .map_err(|error| DomainError(format!("timestamp hour is invalid: {error}")))?;
    let minute = value[14..16]
        .parse::<i128>()
        .map_err(|error| DomainError(format!("timestamp minute is invalid: {error}")))?;
    let second = value[17..19]
        .parse::<i128>()
        .map_err(|error| DomainError(format!("timestamp second is invalid: {error}")))?;
    let micros = value[20..26]
        .parse::<i128>()
        .map_err(|error| DomainError(format!("timestamp fraction is invalid: {error}")))?;
    Ok((((days * 24 + hour) * 60 + minute) * 60 + second) * 1_000_000 + micros)
}

fn parse_bool(value: &str, label: &str) -> Result<bool, DomainError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(DomainError(format!("{label} must be true or false"))),
    }
}

fn parse_bounded(value: &str, label: &str, minimum: u32, maximum: u32) -> Result<u32, DomainError> {
    let value = value
        .parse::<u32>()
        .map_err(|error| DomainError(format!("{label} must be an integer: {error}")))?;
    if !(minimum..=maximum).contains(&value) {
        return Err(DomainError(format!(
            "{label} must be between {minimum} and {maximum}"
        )));
    }
    Ok(value)
}

fn parse_usize(value: &str, label: &str) -> Result<usize, DomainError> {
    value
        .parse::<usize>()
        .map_err(|error| DomainError(format!("{label} is invalid: {error}")))
}

fn leak_state(value: &str) -> Result<&'static str, DomainError> {
    match value {
        "materialized" => Ok("materialized"),
        "no-observations" => Ok("no-observations"),
        _ => Err(DomainError(
            "daily ingestion result status is invalid".to_owned(),
        )),
    }
}

fn optional_timestamp(value: Option<&Timestamp>) -> String {
    value.map_or_else(|| "null".to_owned(), |at| format!("\"{at}\""))
}

fn optional_string(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_owned(),
        |text| format!("\"{}\"", json_escape(text)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use market_radar_connectors::{SecurityMasterClaim, SecurityMasterSnapshotMetadata};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);
    const CONFIG: &str = include_str!("../../../config/v2-daily-ingestion.conf");

    fn snapshot(received_at: &str, symbols: &[&str]) -> SecurityMasterSnapshot {
        let entries = symbols
            .iter()
            .map(|symbol| {
                let mut claim = SecurityMasterClaim::fictional(
                    format!("issuer:{symbol}"),
                    format!("security:{symbol}"),
                    format!("listing:{symbol}"),
                    format!("{symbol} Company"),
                    (*symbol).to_owned(),
                    "NASDAQ".to_owned(),
                    "https://example.invalid/assets".to_owned(),
                )
                .unwrap();
                claim.asset_id = format!("asset-{symbol}");
                claim.asset_class = "us_equity".to_owned();
                claim
            })
            .collect();
        let at = Timestamp::parse(received_at).unwrap();
        SecurityMasterSnapshot::new(
            SecurityMasterSnapshotMetadata {
                provider_id: "alpaca-paper-assets".to_owned(),
                source_url: "https://paper-api.alpaca.markets/v2/assets".to_owned(),
                received_at_utc: at.clone(),
                computed_at_utc: at,
                raw_artifact_id: format!("sha256:{}", "a".repeat(64)),
                receipt_id: format!("sha256:{}", "b".repeat(64)),
                duplicate_claim_count: 0,
            },
            entries,
        )
        .unwrap()
    }

    fn coordinator(snapshots: &[SecurityMasterSnapshot]) -> (DailyIngestionCoordinator, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "market-radar-daily-ingestion-{}-{}",
            std::process::id(),
            TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let archive = LocalArchive::new(&root).unwrap();
        let config = DailyIngestionConfig::parse(CONFIG).unwrap();
        let value = DailyIngestionCoordinator {
            archive,
            config,
            identity: Arc::new(RwLock::new(IdentityState::default())),
            lifecycle: Arc::new(Mutex::new(LifecycleState {
                materialization_state: "waiting-for-session",
                ..LifecycleState::default()
            })),
            scheduler_started: Arc::new(AtomicBool::new(false)),
        };
        for snapshot in snapshots {
            value.observe_identity_snapshot(snapshot).unwrap();
        }
        (value, root)
    }

    #[test]
    fn config_keeps_identity_and_action_guards_fail_closed() {
        let config = DailyIngestionConfig::parse(CONFIG).unwrap();
        assert!(config.enabled);
        assert_eq!(config.identity_provider, "alpaca-paper-assets");
        assert!(
            DailyIngestionConfig::parse(&CONFIG.replace(
                "prediction_to_action_permitted=false",
                "prediction_to_action_permitted=true"
            ))
            .is_err()
        );
        assert!(DailyIngestionConfig::parse(&format!("{CONFIG}unknown=true\n")).is_err());
    }

    #[test]
    fn identity_gate_requires_fresh_complete_committed_coverage() {
        let current = snapshot("2026-12-18T13:00:00.000001Z", &["AAPL", "MSFT", "SPY"]);
        let (coordinator, root) = coordinator(&[current]);
        let required = vec!["AAPL".to_owned(), "MSFT".to_owned(), "SPY".to_owned()];
        let ready = coordinator
            .identity_readiness(
                &required,
                &Timestamp::parse("2026-12-18T14:00:00.000001Z").unwrap(),
            )
            .unwrap();
        assert!(ready.ready);
        assert_eq!(ready.state, "ready");

        let missing = coordinator
            .identity_readiness(
                &["AAPL".to_owned(), "QQQ".to_owned()],
                &Timestamp::parse("2026-12-18T14:00:00.000001Z").unwrap(),
            )
            .unwrap();
        assert!(!missing.ready);
        assert_eq!(missing.state, "missing-symbol-identity");
        assert_eq!(missing.missing_symbols, vec!["QQQ"]);

        let stale = coordinator
            .identity_readiness(
                &required,
                &Timestamp::parse("2026-12-20T14:00:00.000001Z").unwrap(),
            )
            .unwrap();
        assert!(!stale.ready);
        assert_eq!(stale.state, "stale-identity");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn session_handoff_and_materialization_result_survive_restart_state() {
        let (coordinator, root) = coordinator(&[]);
        let completion = SessionCompletion {
            session_date: "2026-12-18".to_owned(),
            summary_fingerprint: format!("sha256:{}", "c".repeat(64)),
            replay_fingerprint: Some(format!("sha256:{}", "d".repeat(64))),
            identity_snapshot_id: Some(format!("sha256:{}", "e".repeat(64))),
            identity_snapshot_received_at_utc: Some(
                Timestamp::parse("2026-12-18T13:00:00Z").unwrap(),
            ),
        };
        coordinator
            .notify_session_completion(completion.clone())
            .unwrap();
        assert_eq!(
            coordinator.pending_session().unwrap(),
            Some(completion.clone())
        );
        coordinator
            .record_materialization(
                &completion,
                Some(&format!("sha256:{}", "f".repeat(64))),
                120,
                115,
                "materialized",
            )
            .unwrap();
        assert!(coordinator.pending_session().unwrap().is_none());
        let loaded = load_lifecycle(&LocalArchive::new(&root).unwrap()).unwrap();
        assert_eq!(loaded.materialization_state, "materialized");
        assert_eq!(loaded.feature_rows, 120);
        assert_eq!(loaded.matured_labels, 115);
        fs::remove_dir_all(root).unwrap();
    }
}
