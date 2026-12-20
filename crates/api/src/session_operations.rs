use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use market_radar_archive::{LocalArchive, ObjectStore, StorageTierCounts};
use market_radar_connectors::LiveMarketOperationsSnapshot;
use market_radar_domain::{DomainError, Timestamp, json_escape, sha256_hex};

use crate::daily_ingestion::{DailyIngestionOperationsSnapshot, IdentityReadinessReport};
use crate::market_recorder::MarketRecorderOperationsSnapshot;

const LATEST_PREFLIGHT_INDEX: &str = "audits/session-preflight/latest.mrindex";
const CONFIG_KEYS: [&str; 12] = [
    "session_operations_version",
    "enabled",
    "preflight_max_age_minutes",
    "maximum_unresolved_gaps",
    "maximum_quarantined_frames",
    "rehearsal_timeout_seconds",
    "rehearsal_poll_milliseconds",
    "rehearsal_feed",
    "rehearsal_symbol",
    "automatic_model_training_permitted",
    "prediction_to_action_permitted",
    "broker_routing_permitted",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionOperationsConfig {
    pub preflight_max_age_minutes: u32,
    pub maximum_unresolved_gaps: u64,
    pub maximum_quarantined_frames: u64,
    pub rehearsal_timeout_seconds: u32,
    pub rehearsal_poll_milliseconds: u32,
    pub fingerprint: String,
}

impl SessionOperationsConfig {
    pub fn load(repo_root: &Path) -> Result<Self, DomainError> {
        Self::parse(&fs::read_to_string(
            repo_root.join("config/v2-session-operations.conf"),
        )?)
    }

    pub fn parse(text: &str) -> Result<Self, DomainError> {
        if text.is_empty() || text.len() > 16_384 {
            return Err(DomainError(
                "session operations configuration is outside reviewed byte bounds".to_owned(),
            ));
        }
        let mut values = BTreeMap::<String, String>::new();
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "session operations configuration line {} lacks '='",
                    index + 1
                ))
            })?;
            if key.is_empty()
                || value.is_empty()
                || values.insert(key.to_owned(), value.to_owned()).is_some()
            {
                return Err(DomainError(format!(
                    "invalid or duplicate session operations key: {key}"
                )));
            }
        }
        // orders_permitted is checked separately so older tooling cannot omit it
        // without producing a precise safety-boundary error.
        let mut expected = CONFIG_KEYS.into_iter().collect::<BTreeSet<_>>();
        expected.insert("orders_permitted");
        let actual = values.keys().map(String::as_str).collect::<BTreeSet<_>>();
        if actual != expected {
            return Err(DomainError(format!(
                "session operations configuration keys differ; missing={:?} unknown={:?}",
                expected.difference(&actual).collect::<Vec<_>>(),
                actual.difference(&expected).collect::<Vec<_>>()
            )));
        }
        let required = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .ok_or_else(|| DomainError(format!("missing session operations value: {key}")))
        };
        if required("session_operations_version")? != "1.0.0" {
            return Err(DomainError(
                "session_operations_version must be exactly 1.0.0".to_owned(),
            ));
        }
        if required("enabled")? != "true" {
            return Err(DomainError(
                "session operations must remain enabled".to_owned(),
            ));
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
        if required("rehearsal_feed")? != "test" || required("rehearsal_symbol")? != "FAKEPACA" {
            return Err(DomainError(
                "the safe rehearsal must remain the test/FAKEPACA stream".to_owned(),
            ));
        }
        let bounded = |key: &str, minimum: u32, maximum: u32| {
            let value = required(key)?.parse::<u32>().map_err(|error| {
                DomainError(format!("invalid session operations {key}: {error}"))
            })?;
            if !(minimum..=maximum).contains(&value) {
                return Err(DomainError(format!(
                    "session operations {key} must be between {minimum} and {maximum}"
                )));
            }
            Ok(value)
        };
        let exact_zero = |key: &str| {
            let value = required(key)?.parse::<u64>().map_err(|error| {
                DomainError(format!("invalid session operations {key}: {error}"))
            })?;
            if value != 0 {
                return Err(DomainError(format!("{key} must remain zero")));
            }
            Ok(value)
        };
        Ok(Self {
            preflight_max_age_minutes: bounded("preflight_max_age_minutes", 1, 1_440)?,
            maximum_unresolved_gaps: exact_zero("maximum_unresolved_gaps")?,
            maximum_quarantined_frames: exact_zero("maximum_quarantined_frames")?,
            rehearsal_timeout_seconds: bounded("rehearsal_timeout_seconds", 3, 30)?,
            rehearsal_poll_milliseconds: bounded("rehearsal_poll_milliseconds", 100, 2_000)?,
            fingerprint: format!("sha256:{}", sha256_hex(text.as_bytes())),
        })
    }
}

#[derive(Debug, Clone)]
pub struct SessionOperationsInput {
    pub evaluated_at_utc: Timestamp,
    pub credentials_configured: bool,
    pub identity: IdentityReadinessReport,
    pub recorder: MarketRecorderOperationsSnapshot,
    pub live: LiveMarketOperationsSnapshot,
    pub daily: DailyIngestionOperationsSnapshot,
    pub storage: StorageTierCounts,
    pub recorder_json: String,
    pub live_json: String,
    pub daily_json: String,
}

#[derive(Debug, Clone)]
struct Check {
    control_id: &'static str,
    label: &'static str,
    status: &'static str,
    critical: bool,
    observation: String,
}

impl Check {
    fn json(&self) -> String {
        format!(
            "{{\"control_id\":\"{}\",\"label\":\"{}\",\"status\":\"{}\",\"critical\":{},\"observation\":\"{}\"}}",
            self.control_id,
            self.label,
            self.status,
            self.critical,
            json_escape(&self.observation)
        )
    }
}

#[derive(Debug, Clone)]
pub struct SessionOperations {
    archive: LocalArchive,
    config: SessionOperationsConfig,
}

impl SessionOperations {
    pub fn load(repo_root: &Path, archive: LocalArchive) -> Result<Self, DomainError> {
        Ok(Self {
            archive,
            config: SessionOperationsConfig::load(repo_root)?,
        })
    }

    pub fn status_json(&self, input: &SessionOperationsInput) -> Result<String, DomainError> {
        self.render(input, false)
    }

    pub fn run_preflight(&self, input: &SessionOperationsInput) -> Result<String, DomainError> {
        self.render(input, true)
    }

    fn render(&self, input: &SessionOperationsInput, persist: bool) -> Result<String, DomainError> {
        let checks = self.checks(input);
        let critical_failure = checks.iter().any(|check| check.status == "fail");
        let stream_pending = checks
            .iter()
            .any(|check| check.control_id == "MR-OPS-STREAM-001" && check.status != "pass");
        let state = if critical_failure {
            "blocked"
        } else if stream_pending {
            "ready-with-pending-stream-proof"
        } else {
            "ready"
        };
        let checks_json = checks.iter().map(Check::json).collect::<Vec<_>>().join(",");
        let evidence = self.evidence_json(input, state, &checks_json);
        let mut audit_reference = "null".to_owned();
        let mut last_preflight = self.last_preflight_json()?;
        if persist {
            let digest = sha256_hex(evidence.as_bytes());
            let path = PathBuf::from(format!(
                "audits/session-preflight/utc_date={}/{}.json",
                input.evaluated_at_utc.date(),
                digest
            ));
            let stored = self.archive.put_immutable_object(
                &path,
                evidence.as_bytes(),
                "application/json",
                1,
            )?;
            self.archive.replace_index(
                Path::new(LATEST_PREFLIGHT_INDEX),
                format!("{}\n", path.to_string_lossy()).as_bytes(),
            )?;
            audit_reference = format!(
                "{{\"fingerprint\":\"sha256:{}\",\"path\":\"{}\"}}",
                stored.sha256,
                json_escape(&stored.relative_path.to_string_lossy())
            );
            last_preflight = evidence;
        }
        Ok(format!(
            concat!(
                "{{\"schema_version\":\"session-operations-v1\",",
                "\"evaluated_at_utc\":\"{}\",\"timestamp_resolution\":\"microsecond\",",
                "\"state\":\"{}\",\"preflight_persisted\":{},\"checks\":[{}],",
                "\"storage\":{{\"hot_objects\":{},\"warm_objects\":{},\"cold_objects\":{},",
                "\"checkpoint_history\":{},\"replay_packs\":{}}},",
                "\"rehearsal\":{{\"feed\":\"test\",\"symbol\":\"FAKEPACA\",",
                "\"timeout_seconds\":{},\"poll_milliseconds\":{},",
                "\"proves\":\"credential and transport path only\",",
                "\"does_not_prove\":\"IEX entitlement or market-data quality\"}},",
                "\"policy\":{{\"configuration_fingerprint\":\"{}\",",
                "\"preflight_max_age_minutes\":{},\"maximum_unresolved_gaps\":{},",
                "\"maximum_quarantined_frames\":{}}},",
                "\"recorder\":{},\"live_market\":{},\"daily_ingestion\":{},",
                "\"audit_reference\":{},\"last_preflight\":{},",
                "\"controls\":{{\"automatic_model_training_permitted\":false,",
                "\"prediction_to_action_permitted\":false,\"broker_routing_permitted\":false,",
                "\"orders_permitted\":false}}}}\n"
            ),
            input.evaluated_at_utc,
            state,
            persist,
            checks_json,
            input.storage.hot_objects,
            input.storage.warm_objects,
            input.storage.cold_objects,
            input.storage.checkpoint_history,
            input.storage.replay_packs,
            self.config.rehearsal_timeout_seconds,
            self.config.rehearsal_poll_milliseconds,
            self.config.fingerprint,
            self.config.preflight_max_age_minutes,
            self.config.maximum_unresolved_gaps,
            self.config.maximum_quarantined_frames,
            input.recorder_json.trim(),
            input.live_json.trim(),
            input.daily_json.trim(),
            audit_reference,
            last_preflight,
        ))
    }

    fn checks(&self, input: &SessionOperationsInput) -> Vec<Check> {
        let calendar_covered = input.evaluated_at_utc.date()
            >= input.recorder.calendar_valid_from.as_str()
            && input.evaluated_at_utc.date() <= input.recorder.calendar_valid_through.as_str();
        let recovery_bounded = input.recorder.recovery_enabled
            && usize::try_from(input.recorder.recovery_max_symbols)
                .is_ok_and(|maximum| maximum >= input.recorder.symbols.len());
        let stream_status = if input.live.frames_received > 0
            && input.live.gap_backfill_failed <= self.config.maximum_unresolved_gaps
            && input.live.quarantined_frames <= self.config.maximum_quarantined_frames
        {
            "pass"
        } else if input.live.last_error.is_some() {
            "fail"
        } else {
            "pending"
        };
        vec![
            Check { control_id: "MR-OPS-KEYCHAIN-001", label: "Credentials", status: if input.credentials_configured { "pass" } else { "fail" }, critical: true, observation: if input.credentials_configured { "Alpaca paper credentials are present in macOS Keychain; values were not read into this response.".to_owned() } else { "Alpaca paper credentials are not configured in macOS Keychain.".to_owned() } },
            Check { control_id: "MR-OPS-IDENTITY-001", label: "Security identity", status: if input.identity.ready { "pass" } else { "fail" }, critical: true, observation: input.identity.reason.clone() },
            Check { control_id: "MR-OPS-SCHEDULER-001", label: "Session scheduler", status: if input.recorder.enabled && input.recorder.scheduler_running && input.daily.enabled && input.daily.scheduler_running { "pass" } else { "fail" }, critical: true, observation: format!("Recorder={} scheduler={}; coordinator={} scheduler={}; state={}.", input.recorder.enabled, input.recorder.scheduler_running, input.daily.enabled, input.daily.scheduler_running, input.recorder.state) },
            Check { control_id: "MR-OPS-CALENDAR-001", label: "Market calendar", status: if calendar_covered { "pass" } else { "fail" }, critical: true, observation: format!("Reviewed NYSE calendar coverage is {} through {}; current UTC date is {}.", input.recorder.calendar_valid_from, input.recorder.calendar_valid_through, input.evaluated_at_utc.date()) },
            Check { control_id: "MR-OPS-RECOVERY-001", label: "Bounded recovery", status: if recovery_bounded { "pass" } else { "fail" }, critical: true, observation: format!("Gap recovery enabled={} with page_limit={}, max_pages={}, max_symbols={} for {} watched symbols.", input.recorder.recovery_enabled, input.recorder.recovery_page_limit, input.recorder.recovery_max_pages, input.recorder.recovery_max_symbols, input.recorder.symbols.len()) },
            Check { control_id: "MR-OPS-STREAM-001", label: "Observed stream proof", status: stream_status, critical: false, observation: if input.live.frames_received > 0 { format!("Observed {} frames and {} canonical observations on feed {:?}; gaps={}, failed recoveries={}, quarantined={}. This is source evidence, not canonical truth.", input.live.frames_received, input.live.observations_received, input.live.feed, input.live.gap_markers, input.live.gap_backfill_failed, input.live.quarantined_frames) } else if let Some(error) = input.live.last_error.as_ref() { format!("The last observation attempt failed: {error}") } else { "No frames have been observed in this process yet. The safe rehearsal proves only the credential and transport path, not IEX entitlement.".to_owned() } },
            Check { control_id: "MR-OPS-STORAGE-001", label: "Archive storage", status: "pass", critical: true, observation: format!("Archive catalog is readable: hot={}, warm={}, cold={}, checkpoints={}, replay packs={}. A saved preflight additionally proves immutable writes.", input.storage.hot_objects, input.storage.warm_objects, input.storage.cold_objects, input.storage.checkpoint_history, input.storage.replay_packs) },
            Check { control_id: "MR-OPS-HANDOFF-001", label: "Session handoff", status: if input.daily.last_error.is_some() || input.daily.materialization_state == "retry-scheduled" { "fail" } else if input.daily.last_session_date.is_some() { "pass" } else { "pending" }, critical: false, observation: input.daily.last_session_date.as_ref().map_or_else(|| "No completed session is available yet; sealing and materialization will be evaluated after the first recorded day.".to_owned(), |date| format!("Latest completed session is {date}; materialization state is {} with {} feature rows and {} matured labels.", input.daily.materialization_state, input.daily.feature_rows, input.daily.matured_labels)) },
        ]
    }

    fn evidence_json(&self, input: &SessionOperationsInput, state: &str, checks: &str) -> String {
        format!(
            concat!(
                "{{\"schema_version\":\"session-preflight-audit-v1\",",
                "\"evaluated_at_utc\":\"{}\",\"timestamp_resolution\":\"microsecond\",",
                "\"state\":\"{}\",\"checks\":[{}],",
                "\"configuration_fingerprints\":{{\"session_operations\":\"{}\",",
                "\"market_recorder\":\"{}\",\"daily_ingestion\":\"{}\"}},",
                "\"identity_snapshot_id\":{},\"identity_snapshot_received_at_utc\":{},",
                "\"session\":{{\"recorder_state\":\"{}\",\"current_window\":{},",
                "\"next_window\":{},\"owned_session_date\":{},",
                "\"last_summary_fingerprint\":{},\"last_replay_fingerprint\":{},",
                "\"materialization_state\":\"{}\",\"last_materialization_id\":{},",
                "\"last_materialized_at_utc\":{},\"feature_rows\":{},\"matured_labels\":{}}},",
                "\"storage\":{{\"hot_objects\":{},\"warm_objects\":{},\"cold_objects\":{},",
                "\"checkpoint_history\":{},\"replay_packs\":{}}},",
                "\"observed_counts\":{{\"frames\":{},\"observations\":{},\"gaps\":{},",
                "\"failed_recoveries\":{},\"quarantined\":{}}},",
                "\"automatic_model_training_permitted\":false,",
                "\"prediction_to_action_permitted\":false,",
                "\"broker_routing_permitted\":false,\"orders_permitted\":false}}\n"
            ),
            input.evaluated_at_utc,
            state,
            checks,
            self.config.fingerprint,
            input.recorder.configuration_fingerprint,
            input.daily.configuration_fingerprint,
            optional_string(input.identity.snapshot_id.as_deref()),
            optional_timestamp(input.identity.snapshot_received_at_utc.as_ref()),
            json_escape(&input.recorder.state),
            input
                .recorder
                .current_window
                .as_ref()
                .map_or_else(|| "null".to_owned(), |window| window.to_json()),
            input
                .recorder
                .next_window
                .as_ref()
                .map_or_else(|| "null".to_owned(), |window| window.to_json()),
            optional_string(input.recorder.owned_session_date.as_deref()),
            optional_string(input.recorder.last_summary_fingerprint.as_deref()),
            optional_string(input.recorder.last_replay_fingerprint.as_deref()),
            json_escape(&input.daily.materialization_state),
            optional_string(input.daily.last_materialization_id.as_deref()),
            optional_timestamp(input.daily.last_materialized_at_utc.as_ref()),
            input.daily.feature_rows,
            input.daily.matured_labels,
            input.storage.hot_objects,
            input.storage.warm_objects,
            input.storage.cold_objects,
            input.storage.checkpoint_history,
            input.storage.replay_packs,
            input.live.frames_received,
            input.live.observations_received,
            input.live.gap_markers,
            input.live.gap_backfill_failed,
            input.live.quarantined_frames,
        )
    }

    fn last_preflight_json(&self) -> Result<String, DomainError> {
        let Some(index) = self.archive.get_object(Path::new(LATEST_PREFLIGHT_INDEX))? else {
            return Ok("null".to_owned());
        };
        let path = String::from_utf8(index)
            .map_err(|_| DomainError("session preflight index is not UTF-8".to_owned()))?;
        let path = path.trim();
        if !path.starts_with("audits/session-preflight/utc_date=") || !path.ends_with(".json") {
            return Err(DomainError(
                "session preflight index is outside its audit namespace".to_owned(),
            ));
        }
        let bytes = self.archive.get_object(Path::new(path))?.ok_or_else(|| {
            DomainError("session preflight index points to a missing audit".to_owned())
        })?;
        String::from_utf8(bytes)
            .map(|value| value.trim().to_owned())
            .map_err(|_| DomainError("session preflight audit is not UTF-8".to_owned()))
    }
}

fn optional_string(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_owned(),
        |text| format!("\"{}\"", json_escape(text)),
    )
}

fn optional_timestamp(value: Option<&Timestamp>) -> String {
    value.map_or_else(|| "null".to_owned(), |at| format!("\"{at}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_config_keeps_rehearsal_and_order_boundary_fixed() {
        let text = fs::read_to_string("../../config/v2-session-operations.conf").unwrap();
        let parsed = SessionOperationsConfig::parse(&text).unwrap();
        assert_eq!(parsed.maximum_unresolved_gaps, 0);
        assert!(
            SessionOperationsConfig::parse(
                &text.replace("orders_permitted=false", "orders_permitted=true")
            )
            .is_err()
        );
        assert!(
            SessionOperationsConfig::parse(
                &text.replace("rehearsal_symbol=FAKEPACA", "rehearsal_symbol=AAPL")
            )
            .is_err()
        );
    }
}
