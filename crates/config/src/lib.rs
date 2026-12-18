//! Typed, versioned configuration snapshots and a durable local registry.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use market_radar_domain::{
    DomainError, Timestamp, decode_fields, encode_fields, is_sha256_identifier, json_escape,
    sha256_hex,
};

static TEMPORARY_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);
const CONFIG_REFERENCE_MAGIC: &[u8; 8] = b"MRCFG1\0\0";
const MAX_CONFIG_BYTES: usize = 64 * 1024;
const MAX_HISTORY_LIMIT: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConfigKind {
    FusionPolicy,
    Runtime,
    StateMachine,
    MarketStates,
    StrategyLab,
    PaperSimulation,
    Ingestion,
}

impl ConfigKind {
    pub const ALL: [Self; 7] = [
        Self::FusionPolicy,
        Self::Runtime,
        Self::StateMachine,
        Self::MarketStates,
        Self::StrategyLab,
        Self::PaperSimulation,
        Self::Ingestion,
    ];

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "fusion-policy" => Some(Self::FusionPolicy),
            "runtime" => Some(Self::Runtime),
            "state-machine" => Some(Self::StateMachine),
            "market-states" => Some(Self::MarketStates),
            "strategy-lab" => Some(Self::StrategyLab),
            "paper-simulation" => Some(Self::PaperSimulation),
            "ingestion" => Some(Self::Ingestion),
            _ => None,
        }
    }

    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::FusionPolicy => "fusion-policy",
            Self::Runtime => "runtime",
            Self::StateMachine => "state-machine",
            Self::MarketStates => "market-states",
            Self::StrategyLab => "strategy-lab",
            Self::PaperSimulation => "paper-simulation",
            Self::Ingestion => "ingestion",
        }
    }

    #[must_use]
    pub fn reload_class(self) -> ReloadClass {
        match self {
            Self::FusionPolicy
            | Self::Runtime
            | Self::StateMachine
            | Self::MarketStates
            | Self::StrategyLab
            | Self::PaperSimulation => ReloadClass::Hot,
            Self::Ingestion => ReloadClass::DrainRestart,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadClass {
    Hot,
    DrainRestart,
}

impl ReloadClass {
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            Self::Hot => "hot",
            Self::DrainRestart => "drain-restart",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "hot" => Some(Self::Hot),
            "drain-restart" => Some(Self::DrainRestart),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigSnapshot {
    pub kind: ConfigKind,
    pub revision: u64,
    pub fingerprint: String,
    pub parent_fingerprint: Option<String>,
    pub activated_at_utc: Timestamp,
    pub actor: String,
    pub reload_class: ReloadClass,
    pub text: String,
}

impl ConfigSnapshot {
    #[must_use]
    pub fn to_json(&self) -> String {
        let parent = self.parent_fingerprint.as_ref().map_or_else(
            || "null".to_owned(),
            |value| format!("\"{}\"", json_escape(value)),
        );
        format!(
            concat!(
                "{{\"kind\":\"{}\",\"revision\":{},",
                "\"fingerprint\":\"{}\",\"parent_fingerprint\":{},",
                "\"activated_at_utc\":\"{}\",\"actor\":\"{}\",",
                "\"reload_class\":\"{}\",\"text\":\"{}\"}}"
            ),
            self.kind.token(),
            self.revision,
            self.fingerprint,
            parent,
            self.activated_at_utc,
            json_escape(&self.actor),
            self.reload_class.token(),
            json_escape(&self.text)
        )
    }

    fn reference_record(&self) -> Vec<u8> {
        let mut bytes = CONFIG_REFERENCE_MAGIC.to_vec();
        let revision = self.revision.to_string();
        bytes.extend_from_slice(&encode_fields(&[
            self.kind.token(),
            &revision,
            &self.fingerprint,
            self.parent_fingerprint.as_deref().unwrap_or_default(),
            self.activated_at_utc.as_str(),
            &self.actor,
            self.reload_class.token(),
        ]));
        bytes
    }

    fn from_reference(bytes: &[u8], text: String) -> Result<Self, DomainError> {
        if !bytes.starts_with(CONFIG_REFERENCE_MAGIC) {
            return Err(DomainError(
                "configuration reference magic is invalid".to_owned(),
            ));
        }
        let fields = decode_fields(&bytes[CONFIG_REFERENCE_MAGIC.len()..], 7)?;
        let kind = ConfigKind::parse(&fields[0])
            .ok_or_else(|| DomainError("configuration kind is invalid".to_owned()))?;
        let revision = fields[1]
            .parse::<u64>()
            .map_err(|error| DomainError(format!("configuration revision is invalid: {error}")))?;
        let fingerprint = fields[2].clone();
        let parent_fingerprint = (!fields[3].is_empty()).then(|| fields[3].clone());
        let activated_at_utc = Timestamp::parse(&fields[4])?;
        let actor = fields[5].clone();
        let reload_class = ReloadClass::parse(&fields[6])
            .ok_or_else(|| DomainError("configuration reload class is invalid".to_owned()))?;
        validate_snapshot_fields(
            kind,
            &fingerprint,
            parent_fingerprint.as_deref(),
            &actor,
            reload_class,
            &text,
        )?;
        Ok(Self {
            kind,
            revision,
            fingerprint,
            parent_fingerprint,
            activated_at_utc,
            actor,
            reload_class,
            text,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ConfigRegistry {
    root: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl ConfigRegistry {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, DomainError> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self {
            root,
            lock: Arc::new(Mutex::new(())),
        })
    }

    pub fn ensure_baseline(
        &self,
        kind: ConfigKind,
        text: &str,
    ) -> Result<ConfigSnapshot, DomainError> {
        validate_text(text)?;
        let _guard = self
            .lock
            .lock()
            .map_err(|_| DomainError("configuration registry lock is poisoned".to_owned()))?;
        if let Some(active) = self.read_active_unlocked(kind)? {
            return Ok(active);
        }
        let snapshot = ConfigSnapshot {
            kind,
            revision: 0,
            fingerprint: fingerprint(text),
            parent_fingerprint: None,
            activated_at_utc: Timestamp::now_utc()?,
            actor: "repository-baseline".to_owned(),
            reload_class: kind.reload_class(),
            text: text.to_owned(),
        };
        self.persist_unlocked(&snapshot)?;
        Ok(snapshot)
    }

    pub fn active(&self, kind: ConfigKind) -> Result<Option<ConfigSnapshot>, DomainError> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| DomainError("configuration registry lock is poisoned".to_owned()))?;
        self.read_active_unlocked(kind)
    }

    pub fn activate(
        &self,
        kind: ConfigKind,
        text: &str,
        base_fingerprint: &str,
        actor: &str,
    ) -> Result<ConfigSnapshot, DomainError> {
        validate_text(text)?;
        validate_actor(actor)?;
        let _guard = self
            .lock
            .lock()
            .map_err(|_| DomainError("configuration registry lock is poisoned".to_owned()))?;
        let current = self
            .read_active_unlocked(kind)?
            .ok_or_else(|| DomainError("configuration baseline is not registered".to_owned()))?;
        if current.fingerprint != base_fingerprint {
            return Err(DomainError(
                "configuration changed after review; reload and review again".to_owned(),
            ));
        }
        if current.text == text {
            return Ok(current);
        }
        let snapshot = ConfigSnapshot {
            kind,
            revision: current.revision.saturating_add(1),
            fingerprint: fingerprint(text),
            parent_fingerprint: Some(current.fingerprint),
            activated_at_utc: Timestamp::now_utc()?,
            actor: actor.to_owned(),
            reload_class: kind.reload_class(),
            text: text.to_owned(),
        };
        self.persist_unlocked(&snapshot)?;
        Ok(snapshot)
    }

    pub fn history(
        &self,
        kind: ConfigKind,
        limit: usize,
    ) -> Result<Vec<ConfigSnapshot>, DomainError> {
        if limit == 0 || limit > MAX_HISTORY_LIMIT {
            return Err(DomainError(
                "configuration history limit exceeds reviewed bounds".to_owned(),
            ));
        }
        let _guard = self
            .lock
            .lock()
            .map_err(|_| DomainError("configuration registry lock is poisoned".to_owned()))?;
        let root = self.history_root(kind);
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut paths = fs::read_dir(root)?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|value| value == "mrconfigref")
            })
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        paths.sort();
        let start = paths.len().saturating_sub(limit);
        paths[start..]
            .iter()
            .map(|path| self.read_reference(path))
            .collect()
    }

    fn read_active_unlocked(
        &self,
        kind: ConfigKind,
    ) -> Result<Option<ConfigSnapshot>, DomainError> {
        let path = self.active_path(kind);
        if !path.exists() {
            return Ok(None);
        }
        self.read_reference(&path).map(Some)
    }

    fn read_reference(&self, path: &Path) -> Result<ConfigSnapshot, DomainError> {
        let reference = fs::read(path)?;
        if !reference.starts_with(CONFIG_REFERENCE_MAGIC) {
            return Err(DomainError(
                "configuration reference magic is invalid".to_owned(),
            ));
        }
        let fields = decode_fields(&reference[CONFIG_REFERENCE_MAGIC.len()..], 7)?;
        let fingerprint = fields
            .get(2)
            .ok_or_else(|| DomainError("configuration fingerprint is missing".to_owned()))?;
        if !is_sha256_identifier(fingerprint) {
            return Err(DomainError(
                "configuration fingerprint is invalid".to_owned(),
            ));
        }
        let text = fs::read_to_string(self.content_path(fingerprint))?;
        ConfigSnapshot::from_reference(&reference, text)
    }

    fn persist_unlocked(&self, snapshot: &ConfigSnapshot) -> Result<(), DomainError> {
        validate_snapshot_fields(
            snapshot.kind,
            &snapshot.fingerprint,
            snapshot.parent_fingerprint.as_deref(),
            &snapshot.actor,
            snapshot.reload_class,
            &snapshot.text,
        )?;
        let expected = fingerprint(&snapshot.text);
        if expected != snapshot.fingerprint {
            return Err(DomainError(
                "configuration content does not match its fingerprint".to_owned(),
            ));
        }
        self.write_immutable(
            &self.content_path(&snapshot.fingerprint),
            snapshot.text.as_bytes(),
        )?;
        let reference = snapshot.reference_record();
        self.write_immutable(&self.history_path(snapshot), &reference)?;
        self.write_replace_atomic(&self.active_path(snapshot.kind), &reference)
    }

    fn content_path(&self, fingerprint: &str) -> PathBuf {
        self.root.join(format!(
            "snapshots/sha256={}/config.conf",
            fingerprint.trim_start_matches("sha256:")
        ))
    }

    fn active_path(&self, kind: ConfigKind) -> PathBuf {
        self.root
            .join(format!("active/{}.mrconfigref", kind.token()))
    }

    fn history_root(&self, kind: ConfigKind) -> PathBuf {
        self.root.join(format!("history/kind={}", kind.token()))
    }

    fn history_path(&self, snapshot: &ConfigSnapshot) -> PathBuf {
        self.history_root(snapshot.kind).join(format!(
            "revision={:020}-{}.mrconfigref",
            snapshot.revision,
            snapshot.fingerprint.trim_start_matches("sha256:")
        ))
    }

    fn write_immutable(&self, destination: &Path, bytes: &[u8]) -> Result<(), DomainError> {
        if destination.exists() {
            if fs::read(destination)? == bytes {
                return Ok(());
            }
            return Err(DomainError(format!(
                "immutable configuration object differs: {}",
                destination.display()
            )));
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = temporary_path(destination);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        match fs::hard_link(&temporary, destination) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::read(destination)? != bytes {
                    fs::remove_file(&temporary)?;
                    return Err(DomainError(
                        "configuration object was concurrently changed".to_owned(),
                    ));
                }
            }
            Err(error) => {
                fs::remove_file(&temporary)?;
                return Err(error.into());
            }
        }
        fs::remove_file(temporary)?;
        Ok(())
    }

    fn write_replace_atomic(&self, destination: &Path, bytes: &[u8]) -> Result<(), DomainError> {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = temporary_path(destination);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(temporary, destination)?;
        Ok(())
    }
}

#[must_use]
pub fn fingerprint(text: &str) -> String {
    format!("sha256:{}", sha256_hex(text.as_bytes()))
}

pub fn parse_exact_config(
    text: &str,
    expected: &[&str],
    label: &str,
) -> Result<BTreeMap<String, String>, DomainError> {
    validate_text(text)?;
    let mut values = BTreeMap::new();
    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| DomainError(format!("{label} config line {} lacks '='", index + 1)))?;
        if values.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(DomainError(format!("duplicate {label} config key: {key}")));
        }
    }
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    let actual = values.keys().map(String::as_str).collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(DomainError(format!(
            "{label} config keys differ from the reviewed contract: expected {expected:?}, found {actual:?}"
        )));
    }
    Ok(values)
}

pub fn required<'a>(
    values: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str, DomainError> {
    values
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| DomainError(format!("missing configuration key: {key}")))
}

pub fn number<T>(values: &BTreeMap<String, String>, key: &str) -> Result<T, DomainError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    required(values, key)?
        .parse::<T>()
        .map_err(|error| DomainError(format!("invalid configuration number {key}: {error}")))
}

fn validate_snapshot_fields(
    kind: ConfigKind,
    fingerprint: &str,
    parent_fingerprint: Option<&str>,
    actor: &str,
    reload_class: ReloadClass,
    text: &str,
) -> Result<(), DomainError> {
    validate_text(text)?;
    validate_actor(actor)?;
    if !is_sha256_identifier(fingerprint)
        || parent_fingerprint.is_some_and(|value| !is_sha256_identifier(value))
        || reload_class != kind.reload_class()
    {
        return Err(DomainError(
            "configuration snapshot metadata violates the registry contract".to_owned(),
        ));
    }
    Ok(())
}

fn validate_text(text: &str) -> Result<(), DomainError> {
    if text.is_empty() || text.len() > MAX_CONFIG_BYTES || text.contains('\0') {
        return Err(DomainError(
            "configuration must be non-empty, NUL-free, and no larger than 64 KiB".to_owned(),
        ));
    }
    Ok(())
}

fn validate_actor(actor: &str) -> Result<(), DomainError> {
    if actor.is_empty()
        || actor.len() > 128
        || !actor.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':' | b'@')
        })
    {
        return Err(DomainError(
            "configuration actor identifier is invalid".to_owned(),
        ));
    }
    Ok(())
}

fn temporary_path(destination: &Path) -> PathBuf {
    destination.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        TEMPORARY_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_directory(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "market-radar-config-{label}-{}-{}",
            std::process::id(),
            TEMPORARY_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn snapshots_are_durable_versioned_and_optimistically_locked() {
        let root = temporary_directory("registry");
        let _ = fs::remove_dir_all(&root);
        let registry = ConfigRegistry::new(&root).unwrap();
        let baseline = registry
            .ensure_baseline(ConfigKind::Runtime, "runtime_version=1\nmax_workers=4\n")
            .unwrap();
        assert_eq!(baseline.revision, 0);

        let activated = registry
            .activate(
                ConfigKind::Runtime,
                "runtime_version=1\nmax_workers=8\n",
                &baseline.fingerprint,
                "local-admin-ui",
            )
            .unwrap();
        assert_eq!(activated.revision, 1);
        assert_eq!(activated.parent_fingerprint, Some(baseline.fingerprint));
        assert!(
            registry
                .activate(
                    ConfigKind::Runtime,
                    "runtime_version=1\nmax_workers=2\n",
                    "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "local-admin-ui",
                )
                .is_err()
        );

        let reopened = ConfigRegistry::new(&root)
            .unwrap()
            .active(ConfigKind::Runtime)
            .unwrap()
            .unwrap();
        assert_eq!(reopened, activated);
        assert_eq!(registry.history(ConfigKind::Runtime, 10).unwrap().len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exact_parser_rejects_unknown_and_duplicate_keys() {
        assert!(parse_exact_config("a=1\nb=2\n", &["a", "b"], "test").is_ok());
        assert!(parse_exact_config("a=1\na=2\n", &["a"], "test").is_err());
        assert!(parse_exact_config("a=1\nc=2\n", &["a", "b"], "test").is_err());
    }
}
