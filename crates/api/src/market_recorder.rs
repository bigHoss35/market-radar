use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use market_radar_archive::{LocalArchive, ObjectStore};
use market_radar_connectors::{
    LiveMarketSupervisor, MarketSessionRecorderConfig, MarketSessionWindow,
};
use market_radar_domain::{
    DomainError, Timestamp, json_escape, sha256_hex, utc_date_day_number, utc_date_from_day_number,
};
use market_radar_secrets::MacOsKeychainVault;

use crate::daily_ingestion::{
    DailyIngestionCoordinator, IdentityReadinessReport, SessionCompletion,
};

const ACTIVE_CONFIG_INDEX: &str = "runtime/live-market/recorder/active.mrindex";
const ACTIVE_SESSION_INDEX: &str = "runtime/live-market/recorder/active-session.mrindex";

#[derive(Debug, Clone)]
struct RecorderHealth {
    state: &'static str,
    evaluated_at_utc: Option<Timestamp>,
    current_window: Option<MarketSessionWindow>,
    next_window: Option<MarketSessionWindow>,
    owned_session_date: Option<String>,
    attempted_session_date: Option<String>,
    ticks_since_attempt: u32,
    finalized_dates: BTreeSet<String>,
    last_action_at_utc: Option<Timestamp>,
    last_error: Option<String>,
    last_summary_fingerprint: Option<String>,
    last_summary_at_utc: Option<Timestamp>,
    last_replay_fingerprint: Option<String>,
    identity_snapshot_id: Option<String>,
    identity_snapshot_received_at_utc: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketRecorderOperationsSnapshot {
    pub enabled: bool,
    pub scheduler_running: bool,
    pub state: String,
    pub feed: String,
    pub symbols: Vec<String>,
    pub calendar_valid_from: String,
    pub calendar_valid_through: String,
    pub configuration_fingerprint: String,
    pub current_window: Option<MarketSessionWindow>,
    pub next_window: Option<MarketSessionWindow>,
    pub owned_session_date: Option<String>,
    pub last_summary_fingerprint: Option<String>,
    pub last_replay_fingerprint: Option<String>,
    pub last_error: Option<String>,
    pub recovery_enabled: bool,
    pub recovery_page_limit: u32,
    pub recovery_max_pages: u32,
    pub recovery_max_symbols: u32,
}

impl Default for RecorderHealth {
    fn default() -> Self {
        Self {
            state: "not-started",
            evaluated_at_utc: None,
            current_window: None,
            next_window: None,
            owned_session_date: None,
            attempted_session_date: None,
            ticks_since_attempt: 0,
            finalized_dates: BTreeSet::new(),
            last_action_at_utc: None,
            last_error: None,
            last_summary_fingerprint: None,
            last_summary_at_utc: None,
            last_replay_fingerprint: None,
            identity_snapshot_id: None,
            identity_snapshot_received_at_utc: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MarketSessionRecorder {
    archive: LocalArchive,
    live_market: LiveMarketSupervisor,
    vault: MacOsKeychainVault,
    config: Arc<RwLock<MarketSessionRecorderConfig>>,
    health: Arc<Mutex<RecorderHealth>>,
    started: Arc<AtomicBool>,
    daily_ingestion: DailyIngestionCoordinator,
}

impl MarketSessionRecorder {
    pub fn load(
        repo_root: &Path,
        archive: LocalArchive,
        live_market: LiveMarketSupervisor,
        vault: MacOsKeychainVault,
        daily_ingestion: DailyIngestionCoordinator,
    ) -> Result<Self, DomainError> {
        let baseline = fs::read_to_string(repo_root.join("config/v2-market-recorder.conf"))?;
        let baseline = MarketSessionRecorderConfig::parse(&baseline)?;
        let config = load_active_config(&archive)?.unwrap_or(baseline);
        persist_config(&archive, &config)?;
        let active_session = load_active_session(&archive, &config)?;
        let health = RecorderHealth {
            owned_session_date: active_session
                .as_ref()
                .map(|checkpoint| checkpoint.session_date.clone()),
            identity_snapshot_id: active_session
                .as_ref()
                .and_then(|checkpoint| checkpoint.identity_snapshot_id.clone()),
            identity_snapshot_received_at_utc: active_session
                .and_then(|checkpoint| checkpoint.identity_snapshot_received_at_utc),
            ..RecorderHealth::default()
        };
        Ok(Self {
            archive,
            live_market,
            vault,
            config: Arc::new(RwLock::new(config)),
            health: Arc::new(Mutex::new(health)),
            started: Arc::new(AtomicBool::new(false)),
            daily_ingestion,
        })
    }

    pub fn start(&self) -> Result<(), DomainError> {
        if self
            .started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(());
        }
        let recorder = self.clone();
        thread::Builder::new()
            .name("market-radar-session-recorder".to_owned())
            .spawn(move || recorder.run())
            .map_err(|error| {
                self.started.store(false, Ordering::Release);
                DomainError(format!("market session recorder could not start: {error}"))
            })?;
        Ok(())
    }

    pub fn symbols(&self) -> Result<Vec<String>, DomainError> {
        Ok(self
            .config
            .read()
            .map_err(|_| DomainError("market recorder config lock is poisoned".to_owned()))?
            .symbols
            .clone())
    }

    pub fn update_config(&self, text: &str) -> Result<(), DomainError> {
        if self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?
            .owned_session_date
            .is_some()
        {
            return Err(DomainError(
                "finish the active recorded session before changing its policy".to_owned(),
            ));
        }
        let candidate = MarketSessionRecorderConfig::parse(text)?;
        persist_config(&self.archive, &candidate)?;
        *self
            .config
            .write()
            .map_err(|_| DomainError("market recorder config lock is poisoned".to_owned()))? =
            candidate;
        if let Ok(mut health) = self.health.lock() {
            health.attempted_session_date = None;
            health.ticks_since_attempt = 0;
            health.last_error = None;
        }
        Ok(())
    }

    pub fn health_json(
        &self,
        credentials_configured: bool,
        editable: bool,
    ) -> Result<String, DomainError> {
        let config = self
            .config
            .read()
            .map_err(|_| DomainError("market recorder config lock is poisoned".to_owned()))?
            .clone();
        let health = self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?
            .clone();
        let symbols = config
            .symbols
            .iter()
            .map(|symbol| format!("\"{}\"", json_escape(symbol)))
            .collect::<Vec<_>>()
            .join(",");
        let evaluated_at = health
            .evaluated_at_utc
            .clone()
            .unwrap_or(Timestamp::now_utc()?);
        let identity = self
            .daily_ingestion
            .identity_readiness(&config.symbols, &evaluated_at)?;
        Ok(format!(
            concat!(
                "{{\"schema_version\":\"market-session-recorder-v1\",",
                "\"enabled\":{},\"editable\":{},\"scheduler_running\":{},",
                "\"state\":\"{}\",\"credentials_configured\":{},",
                "\"feed\":\"{}\",\"symbols\":[{}],",
                "\"timezone\":\"{}\",\"calendar_source_url\":\"{}\",",
                "\"calendar_valid_from\":\"{}\",\"calendar_valid_through\":\"{}\",",
                "\"configuration_fingerprint\":\"{}\",\"configuration_text\":\"{}\",",
                "\"timestamp_resolution\":\"microsecond\",",
                "\"evaluated_at_utc\":{},\"current_window\":{},\"next_window\":{},",
                "\"owned_session_date\":{},\"last_action_at_utc\":{},",
                "\"last_summary_fingerprint\":{},\"last_summary_at_utc\":{},",
                "\"last_replay_fingerprint\":{},\"last_error\":{},",
                "\"identity_readiness\":{},",
                "\"orders_permitted\":false}}\n"
            ),
            config.enabled,
            editable,
            self.started.load(Ordering::Acquire),
            health.state,
            credentials_configured,
            json_escape(&config.feed),
            symbols,
            json_escape(&config.timezone),
            "https://www.nyse.com/trade/hours-calendars",
            config.calendar_valid_from,
            config.calendar_valid_through,
            config.fingerprint,
            json_escape(&config.canonical_text()),
            optional_timestamp(health.evaluated_at_utc.as_ref()),
            optional_window(health.current_window.as_ref()),
            optional_window(health.next_window.as_ref()),
            optional_string(health.owned_session_date.as_deref()),
            optional_timestamp(health.last_action_at_utc.as_ref()),
            optional_string(health.last_summary_fingerprint.as_deref()),
            optional_timestamp(health.last_summary_at_utc.as_ref()),
            optional_string(health.last_replay_fingerprint.as_deref()),
            optional_string(health.last_error.as_deref()),
            self.daily_ingestion.identity_json(&identity),
        ))
    }

    pub fn operations_snapshot(&self) -> Result<MarketRecorderOperationsSnapshot, DomainError> {
        let config = self
            .config
            .read()
            .map_err(|_| DomainError("market recorder config lock is poisoned".to_owned()))?
            .clone();
        let health = self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?
            .clone();
        let recovery = config.live_market_config()?;
        Ok(MarketRecorderOperationsSnapshot {
            enabled: config.enabled,
            scheduler_running: self.started.load(Ordering::Acquire),
            state: health.state.to_owned(),
            feed: config.feed,
            symbols: config.symbols,
            calendar_valid_from: config.calendar_valid_from,
            calendar_valid_through: config.calendar_valid_through,
            configuration_fingerprint: config.fingerprint,
            current_window: health.current_window,
            next_window: health.next_window,
            owned_session_date: health.owned_session_date,
            last_summary_fingerprint: health.last_summary_fingerprint,
            last_replay_fingerprint: health.last_replay_fingerprint,
            last_error: health.last_error,
            recovery_enabled: recovery.gap_backfill_enabled,
            recovery_page_limit: recovery.gap_backfill_page_limit,
            recovery_max_pages: recovery.gap_backfill_max_pages,
            recovery_max_symbols: recovery.gap_backfill_max_symbols,
        })
    }

    fn run(self) {
        loop {
            let poll_seconds = self
                .config
                .read()
                .map(|config| config.poll_seconds)
                .unwrap_or(5);
            if let Err(error) = self.tick()
                && let Ok(mut health) = self.health.lock()
            {
                health.state = "degraded";
                health.last_error = Some(error.0);
            }
            thread::sleep(Duration::from_secs(u64::from(poll_seconds)));
        }
    }

    fn tick(&self) -> Result<(), DomainError> {
        let now = Timestamp::now_utc()?;
        let config = self
            .config
            .read()
            .map_err(|_| DomainError("market recorder config lock is poisoned".to_owned()))?
            .clone();
        let current_window = match config.window_for_date(now.date()) {
            Ok(window) => window,
            Err(error) => {
                let mut health = self.health.lock().map_err(|_| {
                    DomainError("market recorder health lock is poisoned".to_owned())
                })?;
                health.state = "calendar-coverage-required";
                health.evaluated_at_utc = Some(now);
                health.current_window = None;
                health.next_window = None;
                health.last_error = Some(error.0);
                return Ok(());
            }
        };
        let next_window = next_window(&config, &now, current_window.as_ref())?;
        {
            let mut health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            health.evaluated_at_utc = Some(now.clone());
            health.current_window = current_window.clone();
            health.next_window = next_window;
            health.ticks_since_attempt = health.ticks_since_attempt.saturating_add(1);
        }
        let owned_session_date = self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?
            .owned_session_date
            .clone();
        if let Some(owned_date) = owned_session_date {
            let owned_window = config.window_for_date(&owned_date)?.ok_or_else(|| {
                DomainError("active recorder checkpoint is not a market session".to_owned())
            })?;
            if owned_date != now.date() || now >= owned_window.closes_at_utc {
                return self.finish_session(&config, &owned_window, &now);
            }
        }
        if !config.enabled {
            let owned = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?
                .owned_session_date
                .is_some();
            if owned && self.live_market.is_running() {
                self.live_market.stop()?;
            }
            let mut health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            health.state = "disabled";
            health.last_error = None;
            return Ok(());
        }
        let Some(window) = current_window else {
            self.set_waiting_state("closed-day");
            return Ok(());
        };
        if now < window.opens_at_utc {
            self.set_waiting_state("waiting-for-open");
            return Ok(());
        }
        if now < window.closes_at_utc {
            self.ensure_recording(&config, &window, &now)?;
            return Ok(());
        }
        self.finish_session(&config, &window, &now)
    }

    fn set_waiting_state(&self, state: &'static str) {
        if let Ok(mut health) = self.health.lock() {
            health.state = state;
            health.last_error = None;
        }
    }

    fn ensure_recording(
        &self,
        config: &MarketSessionRecorderConfig,
        window: &MarketSessionWindow,
        now: &Timestamp,
    ) -> Result<(), DomainError> {
        if self.live_market.is_running() {
            let mut health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            health.state =
                if health.owned_session_date.as_deref() == Some(window.session_date.as_str()) {
                    "recording"
                } else {
                    "observer-in-use"
                };
            health.last_error = None;
            return Ok(());
        }
        let should_attempt = {
            let health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            health.attempted_session_date.as_deref() != Some(window.session_date.as_str())
                || health
                    .ticks_since_attempt
                    .saturating_mul(config.poll_seconds)
                    >= 60
        };
        if !should_attempt {
            return Ok(());
        }
        {
            let mut health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            health.state = "starting";
            health.attempted_session_date = Some(window.session_date.clone());
            health.ticks_since_attempt = 0;
        }
        let identity = self
            .daily_ingestion
            .identity_readiness(&config.symbols, now)?;
        if !identity.ready {
            let mut health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            health.state = "waiting-for-identity";
            health.last_error = Some(identity.reason);
            return Ok(());
        }
        let credentials = self.vault.load().map_err(|_| {
            DomainError("Alpaca credentials are unavailable in macOS Keychain".to_owned())
        })?;
        persist_active_session(&self.archive, config, window, Some(&identity))?;
        if let Err(error) = self
            .live_market
            .start(config.live_market_config()?, credentials)
        {
            let _ = clear_active_session(&self.archive);
            return Err(error);
        }
        let mut health = self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
        health.state = "starting";
        health.owned_session_date = Some(window.session_date.clone());
        health.identity_snapshot_id = identity.snapshot_id;
        health.identity_snapshot_received_at_utc = identity.snapshot_received_at_utc;
        health.last_action_at_utc = Some(now.clone());
        health.last_error = None;
        Ok(())
    }

    fn finish_session(
        &self,
        config: &MarketSessionRecorderConfig,
        window: &MarketSessionWindow,
        now: &Timestamp,
    ) -> Result<(), DomainError> {
        let owned = self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?
            .owned_session_date
            .as_deref()
            == Some(window.session_date.as_str());
        if !owned {
            self.set_waiting_state("session-ended");
            return Ok(());
        }
        if self.live_market.is_running() {
            self.live_market.stop()?;
            let mut health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            health.state = "stopping";
            health.last_action_at_utc = Some(now.clone());
            return Ok(());
        }
        let already_finalized = self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?
            .finalized_dates
            .contains(&window.session_date);
        if already_finalized {
            self.set_waiting_state("session-complete");
            return Ok(());
        }
        if let Ok(mut health) = self.health.lock() {
            health.state = "sealing";
        }
        self.live_market
            .restore_replay_context(config.live_market_config()?, window.opens_at_utc.clone())?;
        let credentials_configured = self.vault.is_configured().unwrap_or(false);
        let observer_health = self.live_market.health_json(credentials_configured)?;
        let quality = self.live_market.session_quality_json()?;
        let publication = self.live_market.publish_external_replay();
        let (replay_json, replay_fingerprint, completion_status) = match publication {
            Ok(value) => (
                value.to_json().trim().to_owned(),
                Some(value.publication_fingerprint),
                "sealed",
            ),
            Err(error) if error.0.contains("no accepted external observations") => {
                ("null".to_owned(), None, "no-observations")
            }
            Err(error) => return Err(error),
        };
        let summary_at = Timestamp::now_utc()?;
        let (identity_snapshot_id, identity_snapshot_received_at_utc) = {
            let health = self
                .health
                .lock()
                .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
            (
                health.identity_snapshot_id.clone(),
                health.identity_snapshot_received_at_utc.clone(),
            )
        };
        let summary = format!(
            concat!(
                "{{\"schema_version\":\"market-session-summary-v1\",",
                "\"session_date\":\"{}\",\"generated_at_utc\":\"{}\",",
                "\"timestamp_resolution\":\"microsecond\",\"status\":\"{}\",",
                "\"configuration_fingerprint\":\"{}\",",
                "\"session_window\":{},\"identity_snapshot_id\":{},",
                "\"identity_snapshot_received_at_utc\":{},",
                "\"quality\":{},\"observer_health\":{},",
                "\"external_replay\":{},\"orders_permitted\":false}}\n"
            ),
            window.session_date,
            summary_at,
            completion_status,
            config.fingerprint,
            window.to_json(),
            optional_string(identity_snapshot_id.as_deref()),
            optional_timestamp(identity_snapshot_received_at_utc.as_ref()),
            quality.trim(),
            observer_health.trim(),
            replay_json,
        );
        let summary_fingerprint = format!("sha256:{}", sha256_hex(summary.as_bytes()));
        let path = PathBuf::from(format!(
            "audits/market-sessions/session_date={}/{}.json",
            window.session_date,
            summary_fingerprint.trim_start_matches("sha256:")
        ));
        self.archive
            .put_immutable_object(&path, summary.as_bytes(), "application/json", 1)?;
        self.archive.replace_index(
            Path::new("audits/market-sessions/latest.mrindex"),
            format!("{}\n", path.to_string_lossy()).as_bytes(),
        )?;
        self.daily_ingestion
            .notify_session_completion(SessionCompletion {
                session_date: window.session_date.clone(),
                summary_fingerprint: summary_fingerprint.clone(),
                replay_fingerprint: replay_fingerprint.clone(),
                identity_snapshot_id: identity_snapshot_id.clone(),
                identity_snapshot_received_at_utc: identity_snapshot_received_at_utc.clone(),
            })?;
        clear_active_session(&self.archive)?;
        let mut health = self
            .health
            .lock()
            .map_err(|_| DomainError("market recorder health lock is poisoned".to_owned()))?;
        health.state = "session-complete";
        health.finalized_dates.insert(window.session_date.clone());
        health.owned_session_date = None;
        health.last_action_at_utc = Some(summary_at.clone());
        health.last_summary_fingerprint = Some(summary_fingerprint);
        health.last_summary_at_utc = Some(summary_at);
        health.last_replay_fingerprint = replay_fingerprint;
        health.identity_snapshot_id = None;
        health.identity_snapshot_received_at_utc = None;
        health.last_error = None;
        Ok(())
    }
}

fn persist_config(
    archive: &LocalArchive,
    config: &MarketSessionRecorderConfig,
) -> Result<(), DomainError> {
    let digest = config.fingerprint.trim_start_matches("sha256:");
    let key = PathBuf::from(format!("runtime/live-market/recorder/config/{digest}.conf"));
    archive.put_immutable_object(
        &key,
        config.canonical_text().as_bytes(),
        "text/plain; charset=utf-8",
        1,
    )?;
    archive.replace_index(
        Path::new(ACTIVE_CONFIG_INDEX),
        format!("{}\n", config.fingerprint).as_bytes(),
    )
}

fn load_active_config(
    archive: &LocalArchive,
) -> Result<Option<MarketSessionRecorderConfig>, DomainError> {
    let Some(index) = archive.get_object(Path::new(ACTIVE_CONFIG_INDEX))? else {
        return Ok(None);
    };
    let fingerprint = std::str::from_utf8(&index)
        .map_err(|_| DomainError("market recorder active index is invalid".to_owned()))?
        .trim();
    if fingerprint.len() != 71 || !fingerprint.starts_with("sha256:") {
        return Err(DomainError(
            "market recorder active index fingerprint is invalid".to_owned(),
        ));
    }
    let key = PathBuf::from(format!(
        "runtime/live-market/recorder/config/{}.conf",
        fingerprint.trim_start_matches("sha256:")
    ));
    let bytes = archive
        .get_object(&key)?
        .ok_or_else(|| DomainError("market recorder active config object is missing".to_owned()))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| DomainError("market recorder active config is not UTF-8".to_owned()))?;
    let config = MarketSessionRecorderConfig::parse(text)?;
    if config.fingerprint != fingerprint {
        return Err(DomainError(
            "market recorder active config fingerprint does not match its index".to_owned(),
        ));
    }
    Ok(Some(config))
}

fn persist_active_session(
    archive: &LocalArchive,
    config: &MarketSessionRecorderConfig,
    window: &MarketSessionWindow,
    identity: Option<&IdentityReadinessReport>,
) -> Result<(), DomainError> {
    archive.replace_index(
        Path::new(ACTIVE_SESSION_INDEX),
        format!(
            concat!(
                "MARKET-RADAR-ACTIVE-SESSION/2\n",
                "session_date={}\nconfiguration_fingerprint={}\n",
                "identity_snapshot_id={}\nidentity_snapshot_received_at_utc={}\n"
            ),
            window.session_date,
            config.fingerprint,
            identity
                .and_then(|report| report.snapshot_id.as_deref())
                .unwrap_or("none"),
            identity
                .and_then(|report| report.snapshot_received_at_utc.as_ref())
                .map_or("none", Timestamp::as_str),
        )
        .as_bytes(),
    )
}

fn clear_active_session(archive: &LocalArchive) -> Result<(), DomainError> {
    archive.replace_index(Path::new(ACTIVE_SESSION_INDEX), b"none\n")
}

fn load_active_session(
    archive: &LocalArchive,
    config: &MarketSessionRecorderConfig,
) -> Result<Option<ActiveSessionCheckpoint>, DomainError> {
    let Some(bytes) = archive.get_object(Path::new(ACTIVE_SESSION_INDEX))? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| DomainError("market recorder session checkpoint is not UTF-8".to_owned()))?;
    if text == "none\n" {
        return Ok(None);
    }
    let mut lines = text.lines();
    let version = lines.next();
    if !matches!(
        version,
        Some("MARKET-RADAR-ACTIVE-SESSION/1" | "MARKET-RADAR-ACTIVE-SESSION/2")
    ) {
        return Err(DomainError(
            "market recorder session checkpoint header is invalid".to_owned(),
        ));
    }
    let session_date = lines
        .next()
        .and_then(|line| line.strip_prefix("session_date="))
        .ok_or_else(|| {
            DomainError("market recorder session checkpoint date is missing".to_owned())
        })?;
    let fingerprint = lines
        .next()
        .and_then(|line| line.strip_prefix("configuration_fingerprint="))
        .ok_or_else(|| {
            DomainError("market recorder session checkpoint fingerprint is missing".to_owned())
        })?;
    let (identity_snapshot_id, identity_snapshot_received_at_utc) = if version
        == Some("MARKET-RADAR-ACTIVE-SESSION/2")
    {
        let snapshot_id = lines
            .next()
            .and_then(|line| line.strip_prefix("identity_snapshot_id="))
            .ok_or_else(|| {
                DomainError("market recorder identity snapshot checkpoint is missing".to_owned())
            })?;
        let received_at = lines
            .next()
            .and_then(|line| line.strip_prefix("identity_snapshot_received_at_utc="))
            .ok_or_else(|| {
                DomainError("market recorder identity receipt checkpoint is missing".to_owned())
            })?;
        (
            (snapshot_id != "none").then(|| snapshot_id.to_owned()),
            if received_at == "none" {
                None
            } else {
                Some(Timestamp::parse(received_at)?)
            },
        )
    } else {
        (None, None)
    };
    if lines.next().is_some()
        || fingerprint != config.fingerprint
        || config.window_for_date(session_date)?.is_none()
    {
        return Err(DomainError(
            "market recorder session checkpoint does not match the active policy".to_owned(),
        ));
    }
    Ok(Some(ActiveSessionCheckpoint {
        session_date: session_date.to_owned(),
        identity_snapshot_id,
        identity_snapshot_received_at_utc,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveSessionCheckpoint {
    session_date: String,
    identity_snapshot_id: Option<String>,
    identity_snapshot_received_at_utc: Option<Timestamp>,
}

fn next_window(
    config: &MarketSessionRecorderConfig,
    now: &Timestamp,
    current: Option<&MarketSessionWindow>,
) -> Result<Option<MarketSessionWindow>, DomainError> {
    if current.is_some_and(|window| now < &window.opens_at_utc) {
        return Ok(current.cloned());
    }
    let day = utc_date_day_number(now.date())?;
    for offset in 1..=14 {
        let date = utc_date_from_day_number(day + offset)?;
        if date > config.calendar_valid_through {
            return Ok(None);
        }
        if let Some(window) = config.window_for_date(&date)? {
            return Ok(Some(window));
        }
    }
    Ok(None)
}

fn optional_window(value: Option<&MarketSessionWindow>) -> String {
    value.map_or_else(|| "null".to_owned(), MarketSessionWindow::to_json)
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn active_session_checkpoint_is_durable_strict_and_clearable() {
        let root = std::env::temp_dir().join(format!(
            "market-radar-recorder-checkpoint-{}-{}",
            std::process::id(),
            TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let archive = LocalArchive::new(&root).unwrap();
        let config = MarketSessionRecorderConfig::parse(include_str!(
            "../../../config/v2-market-recorder.conf"
        ))
        .unwrap();
        let window = config.window_for_date("2026-12-18").unwrap().unwrap();
        assert!(load_active_session(&archive, &config).unwrap().is_none());
        persist_active_session(&archive, &config, &window, None).unwrap();
        assert_eq!(
            load_active_session(&archive, &config)
                .unwrap()
                .map(|checkpoint| checkpoint.session_date),
            Some("2026-12-18".to_owned())
        );
        clear_active_session(&archive).unwrap();
        assert!(load_active_session(&archive, &config).unwrap().is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
