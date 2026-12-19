//! Immutable local archive, event tape, manifests, and audit bundles.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use market_radar_domain::{
    CanonicalEvent, ChangeEnvelope, DomainError, Fingerprints, QualityReport, SourceCheckpoint,
    TAPE_MAGIC, Timestamp, decode_fields, encode_fields, is_sha256_identifier, json_escape,
    sha256_hex, utc_date_day_number,
};

static TEMPORARY_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);
const REPLAY_PACK_MAGIC: &[u8; 8] = b"MRLZSS1\0";
const REPLAY_CATALOG_MAGIC: &[u8; 8] = b"MRCAT1\0\0";
const MAX_REPLAY_PACK_BYTES: usize = 64 * 1024 * 1024;
const MAX_MATCH_LENGTH: usize = u8::MAX as usize;
const MAX_MATCH_CANDIDATES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayPack {
    pub object: StoredObject,
    pub uncompressed_byte_length: u64,
    pub content_sha256: String,
    pub events: Vec<CanonicalEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompressedArtifact {
    pub object: StoredObject,
    pub uncompressed_byte_length: u64,
    pub content_sha256: String,
}

impl CompressedArtifact {
    #[must_use]
    pub fn saved_bytes(&self) -> u64 {
        self.uncompressed_byte_length
            .saturating_sub(self.object.byte_length)
    }
}

impl ReplayPack {
    #[must_use]
    pub fn saved_bytes(&self) -> u64 {
        self.uncompressed_byte_length
            .saturating_sub(self.object.byte_length)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredObject {
    pub relative_path: PathBuf,
    pub media_type: String,
    pub byte_length: u64,
    pub sha256: String,
    pub record_count: usize,
}

/// Minimal immutable object boundary shared by local and future S3-compatible
/// adapters. Domain services address logical keys and never depend on local
/// filesystem paths or overwrite semantics.
pub trait ObjectStore: Send + Sync {
    fn put_immutable_object(
        &self,
        key: &Path,
        bytes: &[u8],
        media_type: &str,
        record_count: usize,
    ) -> Result<StoredObject, DomainError>;

    fn get_object(&self, key: &Path) -> Result<Option<Vec<u8>>, DomainError>;

    /// Atomically replace a small mutable catalog/index object. Immutable
    /// evidence and snapshots must continue to use `put_immutable_object`;
    /// this method exists only for pointers to the current immutable object.
    fn replace_index(&self, key: &Path, bytes: &[u8]) -> Result<(), DomainError>;

    fn verify_stored_object(&self, object: &StoredObject) -> Result<(), DomainError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReplayCatalogEntry {
    knowledge_date: String,
    relative_path: PathBuf,
    media_type: String,
    byte_length: u64,
    stored_sha256: String,
    record_count: usize,
    uncompressed_byte_length: u64,
    content_sha256: String,
}

impl ReplayCatalogEntry {
    fn from_pack(pack: &ReplayPack) -> Result<Self, DomainError> {
        Ok(Self {
            knowledge_date: replay_pack_knowledge_date(&pack.object.relative_path)?.to_owned(),
            relative_path: pack.object.relative_path.clone(),
            media_type: pack.object.media_type.clone(),
            byte_length: pack.object.byte_length,
            stored_sha256: format!("sha256:{}", pack.object.sha256),
            record_count: pack.object.record_count,
            uncompressed_byte_length: pack.uncompressed_byte_length,
            content_sha256: format!("sha256:{}", pack.content_sha256),
        })
    }

    fn ordering_key(&self) -> (&str, usize, &Path) {
        (&self.knowledge_date, self.record_count, &self.relative_path)
    }

    fn to_record(&self) -> Vec<u8> {
        let mut bytes = REPLAY_CATALOG_MAGIC.to_vec();
        let relative_path = self.relative_path.to_string_lossy();
        let byte_length = self.byte_length.to_string();
        let record_count = self.record_count.to_string();
        let uncompressed_byte_length = self.uncompressed_byte_length.to_string();
        bytes.extend_from_slice(&encode_fields(&[
            &self.knowledge_date,
            &relative_path,
            &self.media_type,
            &byte_length,
            &self.stored_sha256,
            &record_count,
            &uncompressed_byte_length,
            &self.content_sha256,
        ]));
        bytes
    }

    fn from_record(bytes: &[u8]) -> Result<Self, DomainError> {
        if !bytes.starts_with(REPLAY_CATALOG_MAGIC) {
            return Err(DomainError("replay catalog magic is invalid".to_owned()));
        }
        let fields = decode_fields(&bytes[REPLAY_CATALOG_MAGIC.len()..], 8)?;
        let entry = Self {
            knowledge_date: safe_date(&fields[0])?,
            relative_path: PathBuf::from(&fields[1]),
            media_type: fields[2].clone(),
            byte_length: fields[3].parse().map_err(|error| {
                DomainError(format!("replay catalog byte length is invalid: {error}"))
            })?,
            stored_sha256: fields[4].clone(),
            record_count: fields[5].parse().map_err(|error| {
                DomainError(format!("replay catalog record count is invalid: {error}"))
            })?,
            uncompressed_byte_length: fields[6].parse().map_err(|error| {
                DomainError(format!(
                    "replay catalog uncompressed length is invalid: {error}"
                ))
            })?,
            content_sha256: fields[7].clone(),
        };
        validate_relative_path(&entry.relative_path)?;
        if entry.media_type != "application/vnd.market-radar.event-tape-v1+mrlzss"
            || !is_sha256_identifier(&entry.stored_sha256)
            || !is_sha256_identifier(&entry.content_sha256)
            || entry.record_count == 0
            || entry.uncompressed_byte_length == 0
            || entry.uncompressed_byte_length > MAX_REPLAY_PACK_BYTES as u64
        {
            return Err(DomainError(
                "replay catalog entry violates the storage contract".to_owned(),
            ));
        }
        Ok(entry)
    }
}

impl StoredObject {
    #[must_use]
    pub fn uri(&self) -> String {
        format!(
            "file://./{}",
            self.relative_path.to_string_lossy().replace('\\', "/")
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub receipt_id: String,
    pub request_id: String,
    pub connector_id: String,
    pub source_id: String,
    pub source_url: String,
    pub received_at_utc: Timestamp,
    pub raw_sha256: String,
    pub raw_uri: String,
    pub byte_length: u64,
    pub fictional: bool,
}

impl Receipt {
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"receipt_id\":\"{}\",\"request_id\":\"{}\",",
                "\"connector_id\":\"{}\",\"source_id\":\"{}\",",
                "\"source_url\":\"{}\",\"received_at_utc\":\"{}\",",
                "\"raw_sha256\":\"{}\",\"raw_uri\":\"{}\",",
                "\"byte_length\":{},\"fictional\":{}}}\n"
            ),
            self.receipt_id,
            json_escape(&self.request_id),
            json_escape(&self.connector_id),
            json_escape(&self.source_id),
            json_escape(&self.source_url),
            self.received_at_utc,
            self.raw_sha256,
            json_escape(&self.raw_uri),
            self.byte_length,
            self.fictional
        )
    }
}

#[derive(Debug, Clone)]
pub struct LocalArchive {
    root: PathBuf,
    catalog_lock: Arc<Mutex<()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageTierCounts {
    pub hot_objects: usize,
    pub warm_objects: usize,
    pub cold_objects: usize,
    pub checkpoint_history: usize,
    pub replay_packs: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageLifecycleReport {
    pub ran_at_utc: Timestamp,
    pub copied_to_cold: usize,
    pub copied_bytes: u64,
    pub removed_from_hot: usize,
    pub removed_hot_bytes: u64,
    pub removed_from_warm: usize,
    pub removed_warm_bytes: u64,
    pub deferred_warm_expiry: usize,
}

impl StorageLifecycleReport {
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"ran_at_utc\":\"{}\",\"copied_to_cold\":{},",
                "\"copied_bytes\":{},\"removed_from_hot\":{},",
                "\"removed_hot_bytes\":{},\"removed_from_warm\":{},",
                "\"removed_warm_bytes\":{},\"deferred_warm_expiry\":{}}}\n"
            ),
            self.ran_at_utc,
            self.copied_to_cold,
            self.copied_bytes,
            self.removed_from_hot,
            self.removed_hot_bytes,
            self.removed_from_warm,
            self.removed_warm_bytes,
            self.deferred_warm_expiry
        )
    }
}

impl LocalArchive {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, DomainError> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self {
            root,
            catalog_lock: Arc::new(Mutex::new(())),
        })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn store_raw(
        &self,
        received_at: &Timestamp,
        source_id: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<StoredObject, DomainError> {
        self.store_raw_with_media_type(
            received_at,
            source_id,
            extension,
            "application/vnd.market-radar.fictional-source-v1",
            bytes,
        )
    }

    pub fn store_raw_with_media_type(
        &self,
        received_at: &Timestamp,
        source_id: &str,
        extension: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StoredObject, DomainError> {
        let source_id = safe_segment(source_id)?;
        let extension = safe_segment(extension)?;
        let digest = sha256_hex(bytes);
        let relative_path = PathBuf::from(format!(
            "raw/received_date={}/hour={}/source={}/{}.{}",
            received_at.date(),
            received_at.hour(),
            source_id,
            digest,
            extension
        ));
        self.write_immutable(&relative_path, bytes)?;
        Ok(StoredObject {
            relative_path,
            media_type: media_type.to_owned(),
            byte_length: bytes.len() as u64,
            sha256: digest,
            record_count: 1,
        })
    }

    pub fn write_receipt(&self, receipt: &Receipt) -> Result<StoredObject, DomainError> {
        let source_id = safe_segment(&receipt.source_id)?;
        let request_id = safe_segment(&receipt.request_id)?;
        let relative_path = PathBuf::from(format!(
            "receipts/received_date={}/hour={}/source={}/{}.json",
            receipt.received_at_utc.date(),
            receipt.received_at_utc.hour(),
            source_id,
            request_id
        ));
        self.write_text(&relative_path, &receipt.to_json(), "application/json", 1)
    }

    pub fn write_quality_report(
        &self,
        received_at: &Timestamp,
        source_id: &str,
        report: &QualityReport,
    ) -> Result<StoredObject, DomainError> {
        let relative_path = PathBuf::from(format!(
            "quality/received_date={}/source={}/{}.json",
            received_at.date(),
            safe_segment(source_id)?,
            report.report_id.trim_start_matches("sha256:")
        ));
        self.write_text(&relative_path, &report.to_json(), "application/json", 1)
    }

    pub fn write_quarantine_marker(
        &self,
        received_at: &Timestamp,
        source_id: &str,
        receipt_id: &str,
        report_id: &str,
    ) -> Result<StoredObject, DomainError> {
        let relative_path = PathBuf::from(format!(
            "quarantine/received_date={}/source={}/{}.json",
            received_at.date(),
            safe_segment(source_id)?,
            safe_segment(receipt_id.trim_start_matches("sha256:"))?
        ));
        let content = format!(
            "{{\"receipt_id\":\"{}\",\"quality_report_id\":\"{}\",\"status\":\"quarantined\"}}\n",
            receipt_id, report_id
        );
        self.write_text(&relative_path, &content, "application/json", 1)
    }

    pub fn write_semantic_report(
        &self,
        date: &str,
        report_id: &str,
        json: &str,
    ) -> Result<StoredObject, DomainError> {
        let relative_path = PathBuf::from(format!(
            "semantic-validation/knowledge_date={}/{}.json",
            safe_date(date)?,
            safe_segment(report_id.trim_start_matches("sha256:"))?
        ));
        self.write_text(&relative_path, json, "application/json", 1)
    }

    pub fn write_intake_event(
        &self,
        received_at: &Timestamp,
        source_id: &str,
        receipt_id: &str,
        event: &CanonicalEvent,
    ) -> Result<StoredObject, DomainError> {
        let relative_path = PathBuf::from(format!(
            "intake-inbox/knowledge_date={}/source={}/receipt={}/{}.mrevent",
            received_at.date(),
            safe_segment(source_id)?,
            safe_segment(receipt_id.trim_start_matches("sha256:"))?,
            safe_segment(event.event_id.trim_start_matches("sha256:"))?
        ));
        self.write_bytes(
            &relative_path,
            &event.to_record(),
            "application/vnd.market-radar.canonical-event-v1",
            1,
        )
    }

    pub fn write_change_envelope(
        &self,
        envelope: &ChangeEnvelope,
        mirror_hot: bool,
        archive_cold: bool,
    ) -> Result<Vec<StoredObject>, DomainError> {
        if !envelope.identity_is_valid() {
            return Err(DomainError(
                "refusing to store an invalid change envelope".to_owned(),
            ));
        }
        let source = safe_segment(&envelope.source_id)?;
        let change = safe_segment(envelope.change_id.trim_start_matches("sha256:"))?;
        let receipt = safe_segment(envelope.receipt_id.trim_start_matches("sha256:"))?;
        let suffix = format!(
            "cdc/knowledge_date={}/hour={}/source={source}/change={change}/receipt={receipt}.mrcdc",
            envelope.received_at_utc.date(),
            envelope.received_at_utc.hour()
        );
        let bytes = envelope.to_record();
        let mut objects = vec![self.write_bytes(
            &PathBuf::from(format!("warm/{suffix}")),
            &bytes,
            "application/vnd.market-radar.change-envelope-v1",
            1,
        )?];
        if mirror_hot {
            objects.push(self.write_bytes(
                &PathBuf::from(format!("hot/{suffix}")),
                &bytes,
                "application/vnd.market-radar.change-envelope-v1",
                1,
            )?);
        }
        if archive_cold {
            objects.push(self.write_bytes(
                &PathBuf::from(format!("cold/{suffix}")),
                &bytes,
                "application/vnd.market-radar.change-envelope-v1",
                1,
            )?);
        }
        Ok(objects)
    }

    pub fn read_change_envelopes(&self) -> Result<Vec<ChangeEnvelope>, DomainError> {
        let mut paths = Vec::new();
        for tier in ["warm/cdc", "cold/cdc"] {
            let root = self.root.join(tier);
            if root.exists() {
                collect_extension_files(&root, "mrcdc", &mut paths)?;
            }
        }
        paths.sort();
        let mut envelopes = BTreeMap::<(String, String), ChangeEnvelope>::new();
        for path in paths {
            let envelope = ChangeEnvelope::from_record(&fs::read(path)?)?;
            envelopes
                .entry((envelope.change_id.clone(), envelope.receipt_id.clone()))
                .or_insert(envelope);
        }
        Ok(envelopes.into_values().collect())
    }

    pub fn write_source_checkpoint(
        &self,
        checkpoint: &SourceCheckpoint,
    ) -> Result<StoredObject, DomainError> {
        if !checkpoint.identity_is_valid() {
            return Err(DomainError(
                "refusing to store an invalid source checkpoint".to_owned(),
            ));
        }
        let connector = safe_segment(&checkpoint.connector_id)?;
        let checkpoint_id = safe_segment(checkpoint.checkpoint_id.trim_start_matches("sha256:"))?;
        let history_path = PathBuf::from(format!(
            "cdc/checkpoint-history/connector={connector}/cursor={}/{checkpoint_id}.mrcheckpoint",
            checkpoint.source_cursor
        ));
        let bytes = checkpoint.to_record();
        let object = self.write_bytes(
            &history_path,
            &bytes,
            "application/vnd.market-radar.source-checkpoint-v1",
            1,
        )?;
        self.write_replace_atomic(
            &PathBuf::from(format!("runtime/checkpoints/{connector}.mrcheckpoint")),
            &bytes,
        )?;
        Ok(object)
    }

    pub fn read_source_checkpoint(
        &self,
        connector_id: &str,
    ) -> Result<Option<SourceCheckpoint>, DomainError> {
        let connector = safe_segment(connector_id)?;
        let path = self
            .root
            .join(format!("runtime/checkpoints/{connector}.mrcheckpoint"));
        if !path.exists() {
            return Ok(None);
        }
        SourceCheckpoint::from_record(&fs::read(path)?).map(Some)
    }

    pub fn storage_tier_counts(&self) -> Result<StorageTierCounts, DomainError> {
        Ok(StorageTierCounts {
            hot_objects: count_extension_if_present(&self.root.join("hot/cdc"), "mrcdc")?,
            warm_objects: count_extension_if_present(&self.root.join("warm/cdc"), "mrcdc")?,
            cold_objects: count_extension_if_present(&self.root.join("cold/cdc"), "mrcdc")?,
            checkpoint_history: count_extension_if_present(
                &self.root.join("cdc/checkpoint-history"),
                "mrcheckpoint",
            )?,
            replay_packs: count_extension_if_present(&self.root.join("warm/replay"), "mrlz")?,
        })
    }

    pub fn apply_cdc_lifecycle(
        &self,
        ran_at_utc: &Timestamp,
        hot_retention_days: u32,
        warm_retention_days: u32,
        cold_after_days: u32,
    ) -> Result<StorageLifecycleReport, DomainError> {
        if hot_retention_days == 0 || warm_retention_days < hot_retention_days {
            return Err(DomainError(
                "storage lifecycle thresholds violate safe tier ordering".to_owned(),
            ));
        }
        let today = utc_date_day_number(ran_at_utc.date())?;
        let mut report = StorageLifecycleReport {
            ran_at_utc: ran_at_utc.clone(),
            copied_to_cold: 0,
            copied_bytes: 0,
            removed_from_hot: 0,
            removed_hot_bytes: 0,
            removed_from_warm: 0,
            removed_warm_bytes: 0,
            deferred_warm_expiry: 0,
        };

        let mut hot_paths = Vec::new();
        let hot_root = self.root.join("hot/cdc");
        if hot_root.exists() {
            collect_extension_files(&hot_root, "mrcdc", &mut hot_paths)?;
        }
        for path in hot_paths {
            let age = partition_age_days(&path, today)?;
            if age >= i64::from(hot_retention_days) {
                let bytes = fs::metadata(&path)?.len();
                fs::remove_file(path)?;
                report.removed_from_hot += 1;
                report.removed_hot_bytes = report.removed_hot_bytes.saturating_add(bytes);
            }
        }

        let mut warm_paths = Vec::new();
        let warm_root = self.root.join("warm/cdc");
        if warm_root.exists() {
            collect_extension_files(&warm_root, "mrcdc", &mut warm_paths)?;
        }
        for path in warm_paths {
            let age = partition_age_days(&path, today)?;
            let relative = path.strip_prefix(&self.root).map_err(|error| {
                DomainError(format!("warm lifecycle path escaped archive: {error}"))
            })?;
            let suffix = relative.strip_prefix("warm").map_err(|error| {
                DomainError(format!("warm lifecycle path has the wrong tier: {error}"))
            })?;
            let cold_relative = PathBuf::from("cold").join(suffix);
            let cold_path = self.root.join(&cold_relative);
            if cold_after_days == 0 || age >= i64::from(cold_after_days) {
                let bytes = fs::read(&path)?;
                let existed = cold_path.exists();
                self.write_immutable(&cold_relative, &bytes)?;
                if !existed {
                    report.copied_to_cold += 1;
                    report.copied_bytes = report
                        .copied_bytes
                        .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
                }
            }
            if age >= i64::from(warm_retention_days) {
                if !cold_path.exists() {
                    report.deferred_warm_expiry += 1;
                    continue;
                }
                if fs::read(&cold_path)? != fs::read(&path)? {
                    return Err(DomainError(
                        "warm CDC object cannot expire before its cold copy is verified".to_owned(),
                    ));
                }
                let bytes = fs::metadata(&path)?.len();
                fs::remove_file(path)?;
                report.removed_from_warm += 1;
                report.removed_warm_bytes = report.removed_warm_bytes.saturating_add(bytes);
            }
        }

        let report_json = report.to_json();
        let report_path = PathBuf::from(format!(
            "lifecycle/run_date={}/{}.json",
            ran_at_utc.date(),
            sha256_hex(report_json.as_bytes())
        ));
        self.write_immutable(&report_path, report_json.as_bytes())?;
        Ok(report)
    }

    pub fn read_intake_events(&self) -> Result<Vec<CanonicalEvent>, DomainError> {
        let mut paths = Vec::new();
        let root = self.root.join("intake-inbox");
        if !root.exists() {
            return Ok(Vec::new());
        }
        collect_extension_files(&root, "mrevent", &mut paths)?;
        paths.sort();
        let mut events = BTreeMap::<String, CanonicalEvent>::new();
        for path in paths {
            let event = CanonicalEvent::from_record(&fs::read(path)?)?;
            if let Some(existing) = events.get_mut(&event.event_id) {
                existing.merge_receipt(&event)?;
            } else {
                events.insert(event.event_id.clone(), event);
            }
        }
        let mut events = events.into_values().collect::<Vec<_>>();
        events.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));
        Ok(events)
    }

    pub fn write_event_tape(
        &self,
        knowledge_date: &str,
        events: &[CanonicalEvent],
    ) -> Result<StoredObject, DomainError> {
        let mut ordered = events.to_vec();
        ordered.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));
        let bytes = encode_event_tape(&ordered)?;
        let relative_path = PathBuf::from(format!(
            "event-tapes/knowledge_date={}/tape_version=1/events.mrtape",
            safe_date(knowledge_date)?
        ));
        let object = self.write_bytes(
            &relative_path,
            &bytes,
            "application/vnd.market-radar.event-tape-v1",
            ordered.len(),
        )?;
        self.write_sidecar_hash(&object)?;
        Ok(object)
    }

    pub fn read_event_tape(&self, path: &Path) -> Result<Vec<CanonicalEvent>, DomainError> {
        decode_event_tape(&fs::read(path)?)
    }

    pub fn write_replay_pack(
        &self,
        knowledge_date: &str,
        events: &[CanonicalEvent],
    ) -> Result<ReplayPack, DomainError> {
        self.write_replay_pack_at(PathBuf::from("warm/replay"), knowledge_date, events)
    }

    /// Store a UI/ML-ready replay projection partitioned by knowledge date,
    /// entity, and observation type. The global pack remains available for
    /// whole-session restore; these packs avoid scanning unrelated entities.
    pub fn write_entity_replay_pack(
        &self,
        knowledge_date: &str,
        entity_id: &str,
        data_type: &str,
        events: &[CanonicalEvent],
    ) -> Result<ReplayPack, DomainError> {
        let root = PathBuf::from(format!(
            "warm/replay/entity={}/data_type={}",
            partition_segment(entity_id)?,
            safe_segment(data_type)?
        ));
        self.write_replay_pack_at(root, knowledge_date, events)
    }

    /// Publish a sealed replay made only from an external provider's accepted
    /// observations. External packs are deliberately namespaced away from the
    /// fictional reference tape so neither catalog can shadow the other.
    pub fn write_external_replay_pack(
        &self,
        provider_id: &str,
        knowledge_date: &str,
        events: &[CanonicalEvent],
    ) -> Result<ReplayPack, DomainError> {
        let root = PathBuf::from(format!(
            "warm/replay-external/provider={}",
            safe_segment(provider_id)?
        ));
        self.write_replay_pack_at(root, knowledge_date, events)
    }

    pub fn write_external_entity_replay_pack(
        &self,
        provider_id: &str,
        entity_id: &str,
        data_type: &str,
        knowledge_date: &str,
        events: &[CanonicalEvent],
    ) -> Result<ReplayPack, DomainError> {
        let root = PathBuf::from(format!(
            "warm/replay-external/provider={}/entity={}/data_type={}",
            safe_segment(provider_id)?,
            partition_segment(entity_id)?,
            safe_segment(data_type)?
        ));
        self.write_replay_pack_at(root, knowledge_date, events)
    }

    /// Store a bounded, immutable JSONL data product with the same reviewed
    /// lossless codec used by replay. Callers supply a fully partitioned
    /// logical key so storage layout remains a domain concern, not a local
    /// filesystem concern.
    pub fn write_compressed_jsonl(
        &self,
        relative_path: &Path,
        bytes: &[u8],
        record_count: usize,
    ) -> Result<CompressedArtifact, DomainError> {
        if bytes.is_empty() || record_count == 0 {
            return Err(DomainError(
                "compressed JSONL artifacts require non-empty rows".to_owned(),
            ));
        }
        if bytes.len() > MAX_REPLAY_PACK_BYTES {
            return Err(DomainError(
                "compressed JSONL artifact exceeds the 64 MiB limit".to_owned(),
            ));
        }
        if relative_path.extension().and_then(|value| value.to_str()) != Some("mrlz") {
            return Err(DomainError(
                "compressed JSONL artifact keys must end in .mrlz".to_owned(),
            ));
        }
        let content_sha256 = sha256_hex(bytes);
        let packed = lzss_compress(bytes)?;
        let object = self.write_bytes(
            relative_path,
            &packed,
            "application/x-ndjson+mrlzss",
            record_count,
        )?;
        self.write_sidecar_hash(&object)?;
        Ok(CompressedArtifact {
            object,
            uncompressed_byte_length: bytes.len() as u64,
            content_sha256,
        })
    }

    fn write_replay_pack_at(
        &self,
        root: PathBuf,
        knowledge_date: &str,
        events: &[CanonicalEvent],
    ) -> Result<ReplayPack, DomainError> {
        if events.is_empty() {
            return Err(DomainError(
                "replay pack cannot describe an empty event set".to_owned(),
            ));
        }
        let mut ordered = events.to_vec();
        ordered.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));
        let tape = encode_event_tape(&ordered)?;
        if tape.len() > MAX_REPLAY_PACK_BYTES {
            return Err(DomainError(
                "replay pack exceeds the 64 MiB decompression limit".to_owned(),
            ));
        }
        let content_sha256 = sha256_hex(&tape);
        let packed = lzss_compress(&tape)?;
        let relative_path = root.join(format!(
            "knowledge_date={}/content={}/events.mrtape.mrlz",
            safe_date(knowledge_date)?,
            content_sha256
        ));
        let object = self.write_bytes(
            &relative_path,
            &packed,
            "application/vnd.market-radar.event-tape-v1+mrlzss",
            ordered.len(),
        )?;
        self.write_sidecar_hash(&object)?;
        let pack = ReplayPack {
            object,
            uncompressed_byte_length: tape.len() as u64,
            content_sha256,
            events: ordered,
        };
        self.update_replay_catalog(&root, &pack)?;
        Ok(pack)
    }

    pub fn read_latest_replay_pack(&self) -> Result<Option<ReplayPack>, DomainError> {
        self.read_latest_replay_pack_at(self.root.join("warm/replay"), true)
    }

    pub fn latest_replay_content_fingerprint(&self) -> Result<Option<String>, DomainError> {
        self.latest_replay_content_fingerprint_at(self.root.join("warm/replay"), true)
    }

    pub fn read_latest_entity_replay_pack(
        &self,
        entity_id: &str,
        data_type: &str,
    ) -> Result<Option<ReplayPack>, DomainError> {
        let root = self.root.join(format!(
            "warm/replay/entity={}/data_type={}",
            partition_segment(entity_id)?,
            safe_segment(data_type)?
        ));
        self.read_latest_replay_pack_at(root, false)
    }

    pub fn latest_entity_replay_content_fingerprint(
        &self,
        entity_id: &str,
        data_type: &str,
    ) -> Result<Option<String>, DomainError> {
        let root = self.root.join(format!(
            "warm/replay/entity={}/data_type={}",
            partition_segment(entity_id)?,
            safe_segment(data_type)?
        ));
        self.latest_replay_content_fingerprint_at(root, false)
    }

    pub fn read_latest_external_entity_replay_pack(
        &self,
        provider_id: &str,
        entity_id: &str,
        data_type: &str,
    ) -> Result<Option<ReplayPack>, DomainError> {
        let root = self.root.join(format!(
            "warm/replay-external/provider={}/entity={}/data_type={}",
            safe_segment(provider_id)?,
            partition_segment(entity_id)?,
            safe_segment(data_type)?
        ));
        self.read_latest_replay_pack_at(root, false)
    }

    /// Read every verified provider-level external replay partition. Entity
    /// projections are deliberately excluded so repeated copies cannot enter a
    /// training materialization. Content-identical packs collapse by digest.
    pub fn read_all_external_replay_packs(
        &self,
        provider_id: &str,
    ) -> Result<Vec<ReplayPack>, DomainError> {
        let root = self.root.join(format!(
            "warm/replay-external/provider={}",
            safe_segment(provider_id)?
        ));
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut paths = Vec::new();
        collect_extension_files(&root, "mrlz", &mut paths)?;
        paths.sort();
        let mut by_content = BTreeMap::<String, ReplayPack>::new();
        for path in paths {
            if path.components().any(|component| {
                matches!(component, Component::Normal(value) if value.to_string_lossy().starts_with("entity="))
            }) {
                continue;
            }
            self.verify_sidecar(&path)?;
            let packed = fs::read(&path)?;
            let tape = lzss_decompress(&packed)?;
            let events = decode_event_tape(&tape)?;
            let relative_path = path
                .strip_prefix(&self.root)
                .map_err(|error| {
                    DomainError(format!("external replay path escaped archive: {error}"))
                })?
                .to_path_buf();
            let content_sha256 = sha256_hex(&tape);
            by_content
                .entry(content_sha256.clone())
                .or_insert(ReplayPack {
                    object: StoredObject {
                        relative_path,
                        media_type: "application/vnd.market-radar.event-tape-v1+mrlzss".to_owned(),
                        byte_length: packed.len() as u64,
                        sha256: sha256_hex(&packed),
                        record_count: events.len(),
                    },
                    uncompressed_byte_length: tape.len() as u64,
                    content_sha256,
                    events,
                });
        }
        let mut packs = by_content.into_values().collect::<Vec<_>>();
        packs.sort_by(|left, right| left.object.relative_path.cmp(&right.object.relative_path));
        Ok(packs)
    }

    pub fn latest_external_entity_replay_content_fingerprint(
        &self,
        provider_id: &str,
        entity_id: &str,
        data_type: &str,
    ) -> Result<Option<String>, DomainError> {
        let root = self.root.join(format!(
            "warm/replay-external/provider={}/entity={}/data_type={}",
            safe_segment(provider_id)?,
            partition_segment(entity_id)?,
            safe_segment(data_type)?
        ));
        self.latest_replay_content_fingerprint_at(root, false)
    }

    fn latest_replay_content_fingerprint_at(
        &self,
        root: PathBuf,
        exclude_entity_partitions: bool,
    ) -> Result<Option<String>, DomainError> {
        if !root.exists() {
            return Ok(None);
        }
        if let Some(entry) = self.read_replay_catalog(&root)? {
            return Ok(Some(entry.content_sha256));
        }
        Ok(self
            .read_latest_replay_pack_at(root, exclude_entity_partitions)?
            .map(|pack| format!("sha256:{}", pack.content_sha256)))
    }

    fn read_latest_replay_pack_at(
        &self,
        root: PathBuf,
        exclude_entity_partitions: bool,
    ) -> Result<Option<ReplayPack>, DomainError> {
        if !root.exists() {
            return Ok(None);
        }
        if let Some(entry) = self.read_replay_catalog(&root)? {
            return self.read_cataloged_replay_pack(&root, entry).map(Some);
        }
        let mut paths = Vec::new();
        collect_extension_files(&root, "mrlz", &mut paths)?;
        paths.sort();
        let mut selected: Option<ReplayPack> = None;
        for path in paths {
            if exclude_entity_partitions
                && path.components().any(|component| {
                    matches!(component, Component::Normal(value) if value.to_string_lossy().starts_with("entity="))
                })
            {
                continue;
            }
            self.verify_sidecar(&path)?;
            let packed = fs::read(&path)?;
            let tape = lzss_decompress(&packed)?;
            let events = decode_event_tape(&tape)?;
            let relative_path = path
                .strip_prefix(&self.root)
                .map_err(|error| DomainError(format!("replay pack path escaped archive: {error}")))?
                .to_path_buf();
            let candidate = ReplayPack {
                object: StoredObject {
                    relative_path,
                    media_type: "application/vnd.market-radar.event-tape-v1+mrlzss".to_owned(),
                    byte_length: packed.len() as u64,
                    sha256: sha256_hex(&packed),
                    record_count: events.len(),
                },
                uncompressed_byte_length: tape.len() as u64,
                content_sha256: sha256_hex(&tape),
                events,
            };
            let candidate_date = replay_pack_knowledge_date(&candidate.object.relative_path)?;
            let replace = match &selected {
                None => true,
                Some(current) => {
                    let current_date = replay_pack_knowledge_date(&current.object.relative_path)?;
                    (
                        candidate_date,
                        candidate.object.record_count,
                        &candidate.object.relative_path,
                    ) > (
                        current_date,
                        current.object.record_count,
                        &current.object.relative_path,
                    )
                }
            };
            if replace {
                selected = Some(candidate);
            }
        }
        if let Some(pack) = &selected {
            let relative_root = root.strip_prefix(&self.root).map_err(|error| {
                DomainError(format!("replay root escaped the archive: {error}"))
            })?;
            self.update_replay_catalog(relative_root, pack)?;
        }
        Ok(selected)
    }

    fn replay_catalog_path(root: &Path) -> PathBuf {
        root.join("_catalog/latest.mrcatalog")
    }

    fn read_replay_catalog(
        &self,
        absolute_root: &Path,
    ) -> Result<Option<ReplayCatalogEntry>, DomainError> {
        let path = Self::replay_catalog_path(absolute_root);
        if !path.exists() {
            return Ok(None);
        }
        ReplayCatalogEntry::from_record(&fs::read(path)?).map(Some)
    }

    fn update_replay_catalog(
        &self,
        relative_root: &Path,
        pack: &ReplayPack,
    ) -> Result<(), DomainError> {
        validate_relative_path(relative_root)?;
        let _guard = self
            .catalog_lock
            .lock()
            .map_err(|_| DomainError("replay catalog lock is poisoned".to_owned()))?;
        let absolute_root = self.root.join(relative_root);
        let candidate = ReplayCatalogEntry::from_pack(pack)?;
        if !candidate.relative_path.starts_with(relative_root) {
            return Err(DomainError(
                "replay catalog entry is outside its partition root".to_owned(),
            ));
        }
        let catalog_path = Self::replay_catalog_path(&absolute_root);
        let replace = if catalog_path.exists() {
            let current = ReplayCatalogEntry::from_record(&fs::read(&catalog_path)?)?;
            candidate.ordering_key() > current.ordering_key()
        } else {
            true
        };
        if replace {
            let relative_catalog = catalog_path.strip_prefix(&self.root).map_err(|error| {
                DomainError(format!("replay catalog path escaped the archive: {error}"))
            })?;
            self.write_replace_atomic(relative_catalog, &candidate.to_record())?;
        }
        Ok(())
    }

    fn read_cataloged_replay_pack(
        &self,
        absolute_root: &Path,
        entry: ReplayCatalogEntry,
    ) -> Result<ReplayPack, DomainError> {
        let relative_root = absolute_root
            .strip_prefix(&self.root)
            .map_err(|error| DomainError(format!("replay root escaped the archive: {error}")))?;
        if !entry.relative_path.starts_with(relative_root) {
            return Err(DomainError(
                "replay catalog points outside its partition root".to_owned(),
            ));
        }
        let path = self.root.join(&entry.relative_path);
        self.verify_sidecar(&path)?;
        let packed = fs::read(&path)?;
        if packed.len() as u64 != entry.byte_length
            || sha256_hex(&packed) != entry.stored_sha256.trim_start_matches("sha256:")
        {
            return Err(DomainError(
                "cataloged replay object does not match its manifest".to_owned(),
            ));
        }
        let tape = lzss_decompress(&packed)?;
        if tape.len() as u64 != entry.uncompressed_byte_length
            || sha256_hex(&tape) != entry.content_sha256.trim_start_matches("sha256:")
        {
            return Err(DomainError(
                "cataloged replay content does not match its manifest".to_owned(),
            ));
        }
        let events = decode_event_tape(&tape)?;
        if events.len() != entry.record_count {
            return Err(DomainError(
                "cataloged replay record count does not match its manifest".to_owned(),
            ));
        }
        Ok(ReplayPack {
            object: StoredObject {
                relative_path: entry.relative_path,
                media_type: entry.media_type,
                byte_length: entry.byte_length,
                sha256: entry.stored_sha256.trim_start_matches("sha256:").to_owned(),
                record_count: entry.record_count,
            },
            uncompressed_byte_length: entry.uncompressed_byte_length,
            content_sha256: entry
                .content_sha256
                .trim_start_matches("sha256:")
                .to_owned(),
            events,
        })
    }

    pub fn write_state_projection(
        &self,
        date: &str,
        state_machine_fingerprint: &str,
        content: &str,
        closing_fingerprint: &str,
        record_count: usize,
    ) -> Result<StoredObject, DomainError> {
        if !is_sha256_identifier(state_machine_fingerprint)
            || !is_sha256_identifier(closing_fingerprint)
        {
            return Err(DomainError("state fingerprint is invalid".to_owned()));
        }
        let machine = state_machine_fingerprint.trim_start_matches("sha256:");
        let relative_path = PathBuf::from(format!(
            "states/valid_date={}/state_machine={}/closing-state.json",
            safe_date(date)?,
            machine
        ));
        let object = self.write_text(&relative_path, content, "application/json", record_count)?;
        let fingerprint_path = relative_path.with_file_name("closing-state.sha256");
        self.write_immutable(
            &fingerprint_path,
            format!("{closing_fingerprint}\n").as_bytes(),
        )?;
        Ok(object)
    }

    pub fn write_projection(
        &self,
        date: &str,
        projection_fingerprint: &str,
        name: &str,
        content: &str,
        count: usize,
    ) -> Result<StoredObject, DomainError> {
        if !is_sha256_identifier(projection_fingerprint) {
            return Err(DomainError("projection fingerprint is invalid".to_owned()));
        }
        let relative_path = PathBuf::from(format!(
            "projections/projection_version={}/date={}/{}.json",
            projection_fingerprint.trim_start_matches("sha256:"),
            safe_date(date)?,
            safe_segment(name)?
        ));
        self.write_text(&relative_path, content, "application/json", count)
    }

    pub fn write_day_manifest(&self, manifest: &DayManifest) -> Result<StoredObject, DomainError> {
        let relative_path = PathBuf::from(format!(
            "manifests/archive_date={}/day-manifest.json",
            safe_date(&manifest.knowledge_date_utc)?
        ));
        let object = self.write_text(
            &relative_path,
            &manifest.to_json(),
            "application/json",
            manifest.record_count,
        )?;
        self.write_sidecar_hash(&object)?;
        Ok(object)
    }

    pub fn verify_object(&self, object: &StoredObject) -> Result<(), DomainError> {
        let path = self.root.join(&object.relative_path);
        let bytes = fs::read(&path)?;
        if bytes.len() as u64 != object.byte_length || sha256_hex(&bytes) != object.sha256 {
            return Err(DomainError(format!(
                "object integrity verification failed: {}",
                path.display()
            )));
        }
        Ok(())
    }

    pub fn verify_sidecar(&self, object_path: &Path) -> Result<(), DomainError> {
        let sidecar = object_path.with_extension(format!(
            "{}.sha256",
            object_path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
        ));
        let expected = fs::read_to_string(&sidecar)?;
        let actual = sha256_hex(&fs::read(object_path)?);
        if expected.trim() != actual {
            return Err(DomainError(format!(
                "sidecar checksum mismatch: {}",
                object_path.display()
            )));
        }
        Ok(())
    }

    pub fn find_unique(&self, file_name: &str) -> Result<PathBuf, DomainError> {
        let mut matches = Vec::new();
        collect_named_files(&self.root, file_name, &mut matches)?;
        if matches.len() != 1 {
            return Err(DomainError(format!(
                "expected one {file_name}, found {}",
                matches.len()
            )));
        }
        Ok(matches.remove(0))
    }

    fn write_sidecar_hash(&self, object: &StoredObject) -> Result<(), DomainError> {
        let path = object.relative_path.with_extension(format!(
            "{}.sha256",
            object
                .relative_path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
        ));
        self.write_immutable(&path, format!("{}\n", object.sha256).as_bytes())
    }

    fn write_text(
        &self,
        path: &Path,
        content: &str,
        media_type: &str,
        record_count: usize,
    ) -> Result<StoredObject, DomainError> {
        self.write_bytes(path, content.as_bytes(), media_type, record_count)
    }

    fn write_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        media_type: &str,
        record_count: usize,
    ) -> Result<StoredObject, DomainError> {
        self.write_immutable(path, bytes)?;
        Ok(StoredObject {
            relative_path: path.to_path_buf(),
            media_type: media_type.to_owned(),
            byte_length: bytes.len() as u64,
            sha256: sha256_hex(bytes),
            record_count,
        })
    }

    fn write_immutable(&self, relative_path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
        validate_relative_path(relative_path)?;
        let destination = self.root.join(relative_path);
        if destination.exists() {
            if fs::read(&destination)? == bytes {
                return Ok(());
            }
            return Err(DomainError(format!(
                "immutable object already exists with different bytes: {}",
                destination.display()
            )));
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = destination.with_extension(format!(
            "{}.tmp-{}-{}",
            destination
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default(),
            std::process::id(),
            TEMPORARY_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        match fs::hard_link(&temporary, &destination) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::read(&destination)? != bytes {
                    fs::remove_file(&temporary)?;
                    return Err(DomainError(format!(
                        "immutable object was concurrently created with different bytes: {}",
                        destination.display()
                    )));
                }
            }
            Err(error) => {
                fs::remove_file(&temporary)?;
                return Err(error.into());
            }
        }
        fs::remove_file(&temporary)?;
        Ok(())
    }

    fn write_replace_atomic(&self, relative_path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
        validate_relative_path(relative_path)?;
        let destination = self.root.join(relative_path);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = destination.with_extension(format!(
            "tmp-{}-{}",
            std::process::id(),
            TEMPORARY_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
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

impl ObjectStore for LocalArchive {
    fn put_immutable_object(
        &self,
        key: &Path,
        bytes: &[u8],
        media_type: &str,
        record_count: usize,
    ) -> Result<StoredObject, DomainError> {
        self.write_bytes(key, bytes, media_type, record_count)
    }

    fn get_object(&self, key: &Path) -> Result<Option<Vec<u8>>, DomainError> {
        validate_relative_path(key)?;
        let path = self.root.join(key);
        match fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn replace_index(&self, key: &Path, bytes: &[u8]) -> Result<(), DomainError> {
        self.write_replace_atomic(key, bytes)
    }

    fn verify_stored_object(&self, object: &StoredObject) -> Result<(), DomainError> {
        self.verify_object(object)
    }
}

fn replay_pack_knowledge_date(path: &Path) -> Result<&str, DomainError> {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(value) => value.to_str(),
            _ => None,
        })
        .find_map(|component| component.strip_prefix("knowledge_date="))
        .ok_or_else(|| DomainError("replay pack path lacks a knowledge-date partition".to_owned()))
}

fn partition_age_days(path: &Path, today: i64) -> Result<i64, DomainError> {
    let date = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => value.to_str(),
            _ => None,
        })
        .find_map(|component| component.strip_prefix("knowledge_date="))
        .ok_or_else(|| {
            DomainError(format!(
                "CDC object lacks a knowledge-date partition: {}",
                path.display()
            ))
        })?;
    let partition_day = utc_date_day_number(date)?;
    if partition_day > today {
        return Err(DomainError(format!(
            "CDC object is partitioned in the future: {}",
            path.display()
        )));
    }
    Ok(today - partition_day)
}

fn encode_event_tape(events: &[CanonicalEvent]) -> Result<Vec<u8>, DomainError> {
    let mut bytes = TAPE_MAGIC.to_vec();
    for event in events {
        let record = event.to_record();
        let length = u64::try_from(record.len())
            .map_err(|error| DomainError(format!("event record is too large: {error}")))?;
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(&record);
    }
    Ok(bytes)
}

fn decode_event_tape(bytes: &[u8]) -> Result<Vec<CanonicalEvent>, DomainError> {
    if !bytes.starts_with(TAPE_MAGIC) {
        return Err(DomainError("event tape magic is invalid".to_owned()));
    }
    let mut cursor = TAPE_MAGIC.len();
    let mut events = Vec::new();
    while cursor < bytes.len() {
        if bytes.len() - cursor < 8 {
            return Err(DomainError("truncated event record length".to_owned()));
        }
        let length = u64::from_be_bytes(
            bytes[cursor..cursor + 8]
                .try_into()
                .map_err(|_| DomainError("invalid event record length".to_owned()))?,
        );
        cursor += 8;
        let length = usize::try_from(length)
            .map_err(|error| DomainError(format!("event record is too large: {error}")))?;
        let end = cursor
            .checked_add(length)
            .ok_or_else(|| DomainError("event record length overflow".to_owned()))?;
        if end > bytes.len() {
            return Err(DomainError("truncated event record".to_owned()));
        }
        events.push(CanonicalEvent::from_record(&bytes[cursor..end])?);
        cursor = end;
    }
    let mut previous = None;
    for event in &events {
        if previous.is_some_and(|key| key > event.ordering_key()) {
            return Err(DomainError(
                "event tape is not canonically ordered".to_owned(),
            ));
        }
        previous = Some(event.ordering_key());
    }
    Ok(events)
}

fn lzss_compress(input: &[u8]) -> Result<Vec<u8>, DomainError> {
    if input.len() > MAX_REPLAY_PACK_BYTES {
        return Err(DomainError(
            "replay input exceeds the 64 MiB compression limit".to_owned(),
        ));
    }
    let input_length = u64::try_from(input.len())
        .map_err(|error| DomainError(format!("replay input is too large: {error}")))?;
    let mut output = Vec::with_capacity(input.len().saturating_add(16));
    output.extend_from_slice(REPLAY_PACK_MAGIC);
    output.extend_from_slice(&input_length.to_be_bytes());
    let mut candidates = HashMap::<[u8; 3], VecDeque<usize>>::new();
    let mut position = 0;
    while position < input.len() {
        let flag_index = output.len();
        output.push(0);
        let mut flags = 0_u8;
        for bit in 0..8 {
            if position >= input.len() {
                break;
            }
            let mut best_position = 0;
            let mut best_length = 0;
            if position + 3 <= input.len() {
                let key = [input[position], input[position + 1], input[position + 2]];
                if let Some(matches) = candidates.get_mut(&key) {
                    while matches.front().is_some_and(|candidate| {
                        position.saturating_sub(*candidate) > u16::MAX as usize
                    }) {
                        matches.pop_front();
                    }
                    for candidate in matches.iter().rev().take(MAX_MATCH_CANDIDATES) {
                        let limit = MAX_MATCH_LENGTH.min(input.len() - position);
                        let mut length = 0;
                        while length < limit
                            && input[*candidate + length] == input[position + length]
                        {
                            length += 1;
                            if *candidate + length >= position {
                                break;
                            }
                        }
                        if length > best_length {
                            best_position = *candidate;
                            best_length = length;
                        }
                    }
                }
            }
            let consumed = if best_length >= 4 {
                let offset = u16::try_from(position - best_position).map_err(|error| {
                    DomainError(format!("replay match offset is invalid: {error}"))
                })?;
                let length = u8::try_from(best_length).map_err(|error| {
                    DomainError(format!("replay match length is invalid: {error}"))
                })?;
                flags |= 1 << bit;
                output.extend_from_slice(&offset.to_be_bytes());
                output.push(length);
                best_length
            } else {
                output.push(input[position]);
                1
            };
            let end = position + consumed;
            for inserted in position..end {
                if inserted + 3 <= input.len() {
                    let key = [input[inserted], input[inserted + 1], input[inserted + 2]];
                    candidates.entry(key).or_default().push_back(inserted);
                }
            }
            position = end;
        }
        output[flag_index] = flags;
    }
    Ok(output)
}

fn lzss_decompress(input: &[u8]) -> Result<Vec<u8>, DomainError> {
    if input.len() < REPLAY_PACK_MAGIC.len() + 8 || !input.starts_with(REPLAY_PACK_MAGIC) {
        return Err(DomainError("replay pack magic is invalid".to_owned()));
    }
    let length_offset = REPLAY_PACK_MAGIC.len();
    let declared = u64::from_be_bytes(
        input[length_offset..length_offset + 8]
            .try_into()
            .map_err(|_| DomainError("replay pack length is invalid".to_owned()))?,
    );
    let expected = usize::try_from(declared)
        .map_err(|error| DomainError(format!("replay pack length is unsupported: {error}")))?;
    if expected > MAX_REPLAY_PACK_BYTES {
        return Err(DomainError(
            "replay pack exceeds the 64 MiB decompression limit".to_owned(),
        ));
    }
    let mut cursor = length_offset + 8;
    let mut output = Vec::with_capacity(expected);
    while output.len() < expected {
        let flags = *input
            .get(cursor)
            .ok_or_else(|| DomainError("replay pack is truncated before flags".to_owned()))?;
        cursor += 1;
        for bit in 0..8 {
            if output.len() >= expected {
                break;
            }
            if flags & (1 << bit) == 0 {
                let value = *input.get(cursor).ok_or_else(|| {
                    DomainError("replay pack is truncated before a literal".to_owned())
                })?;
                cursor += 1;
                output.push(value);
            } else {
                let token = input.get(cursor..cursor + 3).ok_or_else(|| {
                    DomainError("replay pack is truncated before a match".to_owned())
                })?;
                cursor += 3;
                let offset = usize::from(u16::from_be_bytes([token[0], token[1]]));
                let length = usize::from(token[2]);
                if offset == 0 || offset > output.len() || length < 4 {
                    return Err(DomainError(
                        "replay pack contains an invalid match".to_owned(),
                    ));
                }
                if output.len().saturating_add(length) > expected {
                    return Err(DomainError(
                        "replay pack expands beyond its declared length".to_owned(),
                    ));
                }
                for _ in 0..length {
                    let value = output[output.len() - offset];
                    output.push(value);
                }
            }
        }
    }
    if cursor != input.len() {
        return Err(DomainError(
            "replay pack contains trailing bytes".to_owned(),
        ));
    }
    Ok(output)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayManifest {
    pub manifest_id: String,
    pub knowledge_date_utc: String,
    pub occurred_min_utc: Option<Timestamp>,
    pub occurred_max_utc: Option<Timestamp>,
    pub published_min_utc: Option<Timestamp>,
    pub published_max_utc: Option<Timestamp>,
    pub first_seen_min_utc: Timestamp,
    pub first_seen_max_utc: Timestamp,
    pub event_tape: StoredObject,
    pub record_count: usize,
    pub fingerprints: Fingerprints,
    pub duplicate_receipts: usize,
    pub quarantined: usize,
}

impl DayManifest {
    pub fn new(
        knowledge_date_utc: String,
        events: &[CanonicalEvent],
        event_tape: StoredObject,
        fingerprints: Fingerprints,
        duplicate_receipts: usize,
        quarantined: usize,
    ) -> Result<Self, DomainError> {
        let first_seen_min_utc = events
            .iter()
            .map(|event| &event.first_seen_at_utc)
            .min()
            .cloned()
            .ok_or_else(|| {
                DomainError("manifest cannot describe an empty event tape".to_owned())
            })?;
        let first_seen_max_utc = events
            .iter()
            .map(|event| &event.first_seen_at_utc)
            .max()
            .cloned()
            .ok_or_else(|| {
                DomainError("manifest cannot describe an empty event tape".to_owned())
            })?;
        let mut manifest = Self {
            manifest_id: String::new(),
            knowledge_date_utc,
            occurred_min_utc: events
                .iter()
                .filter_map(|event| event.occurred_at_utc.as_ref())
                .min()
                .cloned(),
            occurred_max_utc: events
                .iter()
                .filter_map(|event| event.occurred_at_utc.as_ref())
                .max()
                .cloned(),
            published_min_utc: events
                .iter()
                .filter_map(|event| event.published_at_utc.as_ref())
                .min()
                .cloned(),
            published_max_utc: events
                .iter()
                .filter_map(|event| event.published_at_utc.as_ref())
                .max()
                .cloned(),
            first_seen_min_utc,
            first_seen_max_utc,
            event_tape,
            record_count: events.len(),
            fingerprints,
            duplicate_receipts,
            quarantined,
        };
        manifest.manifest_id = format!("sha256:{}", sha256_hex(&manifest.identity_bytes()));
        Ok(manifest)
    }

    fn identity_bytes(&self) -> Vec<u8> {
        let mut content = encode_fields(&[
            &self.knowledge_date_utc,
            self.occurred_min_utc.as_ref().map_or("", Timestamp::as_str),
            self.occurred_max_utc.as_ref().map_or("", Timestamp::as_str),
            self.published_min_utc
                .as_ref()
                .map_or("", Timestamp::as_str),
            self.published_max_utc
                .as_ref()
                .map_or("", Timestamp::as_str),
            self.first_seen_min_utc.as_str(),
            self.first_seen_max_utc.as_str(),
            &self.event_tape.uri(),
            &self.event_tape.sha256,
            &self.record_count.to_string(),
            &self.duplicate_receipts.to_string(),
            &self.quarantined.to_string(),
        ]);
        content.extend_from_slice(&self.fingerprints.canonical_bytes());
        content
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let fingerprints = self
            .fingerprints
            .0
            .iter()
            .map(|(name, value)| format!("\"{}\":\"{}\"", json_escape(name), value))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"manifest_schema_version\":\"1.0.0\",",
                "\"manifest_id\":\"{}\",\"environment\":\"fictional-demo\",",
                "\"artifact_type\":\"canonical-event-tape\",",
                "\"partition\":{{\"knowledge_date_utc\":\"{}\",\"source_id\":\"fictional-mixed-sources\"}},",
                "\"time_coverage\":{{\"occurred_min_utc\":{},\"occurred_max_utc\":{},",
                "\"published_min_utc\":{},\"published_max_utc\":{},",
                "\"first_seen_min_utc\":\"{}\",\"first_seen_max_utc\":\"{}\",",
                "\"computed_min_utc\":null,\"computed_max_utc\":null}},",
                "\"objects\":[{{\"uri\":\"{}\",\"media_type\":\"{}\",",
                "\"compression\":\"none\",\"byte_length\":{},\"sha256\":\"{}\",",
                "\"record_count\":{}}}],\"record_count\":{},",
                "\"fingerprints\":{{{}}},",
                "\"lineage\":{{\"activity_id\":\"urn:market-radar:activity:fictional-vertical-slice\",",
                "\"agent_id\":\"urn:market-radar:agent:rust-v2\",\"parent_manifest_ids\":[]}},",
                "\"policy\":{{\"fictional\":true,\"license_class\":\"generated-fictional\",",
                "\"retention_class\":\"local-vertical-slice\",\"confidentiality\":\"public\",",
                "\"redistribution\":\"allowed\"}},",
                "\"quality_counts\":{{\"late\":0,\"corrected\":0,\"deleted\":0,",
                "\"quarantined\":{},\"duplicate_receipts\":{}}},",
                "\"ordering\":[\"first_seen_at_utc\",\"source_sequence_or_zero\",",
                "\"canonical_event_id\"]}}\n"
            ),
            self.manifest_id,
            self.knowledge_date_utc,
            json_timestamp(self.occurred_min_utc.as_ref()),
            json_timestamp(self.occurred_max_utc.as_ref()),
            json_timestamp(self.published_min_utc.as_ref()),
            json_timestamp(self.published_max_utc.as_ref()),
            self.first_seen_min_utc,
            self.first_seen_max_utc,
            json_escape(&self.event_tape.uri()),
            self.event_tape.media_type,
            self.event_tape.byte_length,
            self.event_tape.sha256,
            self.event_tape.record_count,
            self.record_count,
            fingerprints,
            self.quarantined,
            self.duplicate_receipts
        )
    }
}

fn json_timestamp(value: Option<&Timestamp>) -> String {
    value.map_or_else(|| "null".to_owned(), |value| format!("\"{value}\""))
}

#[derive(Debug, Clone)]
pub struct AuditBundle {
    root: PathBuf,
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl AuditBundle {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            files: BTreeMap::new(),
        }
    }

    pub fn add_text(&mut self, path: impl Into<PathBuf>, content: impl Into<String>) {
        self.files.insert(path.into(), content.into().into_bytes());
    }

    pub fn add_bytes(&mut self, path: impl Into<PathBuf>, content: Vec<u8>) {
        self.files.insert(path.into(), content);
    }

    pub fn write(self) -> Result<(), DomainError> {
        let archive = LocalArchive::new(&self.root)?;
        let mut checksums = String::new();
        for (path, bytes) in &self.files {
            validate_relative_path(path)?;
            archive.write_immutable(path, bytes)?;
            checksums.push_str(&format!(
                "{}  {}\n",
                sha256_hex(bytes),
                path.to_string_lossy().replace('\\', "/")
            ));
        }
        archive.write_immutable(Path::new("checksums.sha256"), checksums.as_bytes())?;
        Ok(())
    }
}

pub fn verify_audit_bundle(root: &Path) -> Result<usize, DomainError> {
    let checksums = fs::read_to_string(root.join("checksums.sha256"))?;
    let mut count = 0;
    for line in checksums.lines() {
        let (expected, relative) = line
            .split_once("  ")
            .ok_or_else(|| DomainError("invalid audit checksum line".to_owned()))?;
        let relative = PathBuf::from(relative);
        validate_relative_path(&relative)?;
        let bytes = fs::read(root.join(&relative))?;
        if sha256_hex(&bytes) != expected {
            return Err(DomainError(format!(
                "audit checksum mismatch: {}",
                relative.display()
            )));
        }
        count += 1;
    }
    Ok(count)
}

pub fn copy_tree(source: &Path, destination: &Path) -> Result<(), DomainError> {
    fs::create_dir_all(destination)?;
    let mut entries = fs::read_dir(source)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn collect_named_files(
    root: &Path,
    file_name: &str,
    output: &mut Vec<PathBuf>,
) -> Result<(), DomainError> {
    let mut entries = fs::read_dir(root)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        if entry.file_type()?.is_dir() {
            collect_named_files(&entry.path(), file_name, output)?;
        } else if entry.file_name() == file_name {
            output.push(entry.path());
        }
    }
    Ok(())
}

fn collect_extension_files(
    root: &Path,
    extension: &str,
    output: &mut Vec<PathBuf>,
) -> Result<(), DomainError> {
    let mut entries = fs::read_dir(root)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        if entry.file_type()?.is_dir() {
            collect_extension_files(&entry.path(), extension, output)?;
        } else if entry
            .path()
            .extension()
            .is_some_and(|value| value == extension)
        {
            output.push(entry.path());
        }
    }
    Ok(())
}

fn count_extension_if_present(root: &Path, extension: &str) -> Result<usize, DomainError> {
    if !root.exists() {
        return Ok(0);
    }
    let mut paths = Vec::new();
    collect_extension_files(root, extension, &mut paths)?;
    Ok(paths.len())
}

fn validate_relative_path(path: &Path) -> Result<(), DomainError> {
    if path.as_os_str().is_empty()
        || path.is_absolute()
        || path.components().any(|component| {
            !matches!(component, Component::Normal(_))
                || matches!(component, Component::ParentDir | Component::RootDir)
        })
    {
        return Err(DomainError(format!(
            "unsafe relative path: {}",
            path.display()
        )));
    }
    Ok(())
}

fn safe_segment(value: &str) -> Result<String, DomainError> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(DomainError(format!("unsafe path segment: {value}")));
    }
    Ok(value.to_owned())
}

fn partition_segment(value: &str) -> Result<String, DomainError> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'-' | b'_' | b'.'))
    {
        return Err(DomainError(format!("unsafe partition value: {value}")));
    }
    safe_segment(&value.replace(':', "_"))
}

fn safe_date(value: &str) -> Result<String, DomainError> {
    if value.len() == 10
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[7] == b'-'
        && value
            .bytes()
            .enumerate()
            .filter(|(index, _)| !matches!(index, 4 | 7))
            .all(|(_, byte)| byte.is_ascii_digit())
    {
        Ok(value.to_owned())
    } else {
        Err(DomainError(format!("unsafe date partition: {value}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use market_radar_domain::{EventDraft, ObservationKind};

    fn temporary_directory(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "market-radar-{label}-{}-{}",
            std::process::id(),
            sha256_hex(label.as_bytes())
        ))
    }

    fn replay_events(count: u64) -> Vec<CanonicalEvent> {
        let mut fingerprints = Fingerprints::default();
        fingerprints.insert_sha256("schema", sha256_hex(b"schema"));
        (0..count)
            .map(|index| {
                let second = index % 60;
                let time = Timestamp::parse(&format!("2026-12-17T14:30:{second:02}Z")).unwrap();
                CanonicalEvent::from_draft(
                    EventDraft {
                        kind: ObservationKind::Trade,
                        subject_id: "issuer:COMPRESS".to_owned(),
                        occurred_at_utc: Some(time.clone()),
                        published_at_utc: None,
                        source_sequence: index + 1,
                        source_url: "https://stream.example.invalid/v1/trades".to_owned(),
                        measure: "last_price_usd".to_owned(),
                        value: format!("10.{:02}", index % 10),
                    },
                    format!(
                        "sha256:{}",
                        sha256_hex(format!("artifact-{index}").as_bytes())
                    ),
                    format!(
                        "sha256:{}",
                        sha256_hex(format!("receipt-{index}").as_bytes())
                    ),
                    time,
                    fingerprints.clone(),
                )
            })
            .collect()
    }

    #[test]
    fn immutable_writer_accepts_identical_retry_and_rejects_change() {
        let root = temporary_directory("immutable");
        let _ = fs::remove_dir_all(&root);
        let archive = LocalArchive::new(&root).unwrap();
        archive
            .write_immutable(Path::new("objects/a.txt"), b"same")
            .unwrap();
        archive
            .write_immutable(Path::new("objects/a.txt"), b"same")
            .unwrap();
        assert!(
            archive
                .write_immutable(Path::new("objects/a.txt"), b"different")
                .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn audit_bundle_detects_tampering() {
        let root = temporary_directory("audit");
        let _ = fs::remove_dir_all(&root);
        let mut bundle = AuditBundle::new(&root);
        bundle.add_text("results.json", "{\"status\":\"pass\"}\n");
        bundle.write().unwrap();
        assert_eq!(verify_audit_bundle(&root).unwrap(), 1);
        fs::write(root.join("results.json"), b"tampered").unwrap();
        assert!(verify_audit_bundle(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn path_traversal_is_rejected() {
        assert!(validate_relative_path(Path::new("../escape")).is_err());
        assert!(safe_segment("bad/source").is_err());
    }

    #[test]
    fn lifecycle_copies_before_expiry_and_records_an_immutable_audit() {
        let root = temporary_directory("lifecycle");
        let _ = fs::remove_dir_all(&root);
        let archive = LocalArchive::new(&root).unwrap();
        let hot = Path::new("hot/cdc/knowledge_date=2026-01-01/source_id=fictional/change.mrcdc");
        let warm = Path::new("warm/cdc/knowledge_date=2026-01-01/source_id=fictional/change.mrcdc");
        archive.write_immutable(hot, b"hot projection").unwrap();
        archive.write_immutable(warm, b"canonical change").unwrap();

        let report = archive
            .apply_cdc_lifecycle(
                &Timestamp::parse("2026-04-02T00:00:00Z").unwrap(),
                7,
                90,
                90,
            )
            .unwrap();

        assert_eq!(report.removed_from_hot, 1);
        assert_eq!(report.copied_to_cold, 1);
        assert_eq!(report.removed_from_warm, 1);
        assert!(!root.join(hot).exists());
        assert!(!root.join(warm).exists());
        assert_eq!(
            fs::read(
                root.join("cold/cdc/knowledge_date=2026-01-01/source_id=fictional/change.mrcdc")
            )
            .unwrap(),
            b"canonical change"
        );
        assert_eq!(
            count_extension_if_present(&root.join("lifecycle/run_date=2026-04-02"), "json")
                .unwrap(),
            1
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lifecycle_defers_warm_expiry_until_a_later_cold_threshold() {
        let root = temporary_directory("lifecycle-deferred");
        let _ = fs::remove_dir_all(&root);
        let archive = LocalArchive::new(&root).unwrap();
        let warm = Path::new("warm/cdc/knowledge_date=2026-01-01/source_id=fictional/change.mrcdc");
        archive.write_immutable(warm, b"canonical change").unwrap();

        let report = archive
            .apply_cdc_lifecycle(
                &Timestamp::parse("2026-04-02T00:00:00Z").unwrap(),
                7,
                90,
                365,
            )
            .unwrap();

        assert_eq!(report.deferred_warm_expiry, 1);
        assert_eq!(report.removed_from_warm, 0);
        assert!(root.join(warm).exists());
        assert!(!root.join("cold/cdc").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replay_pack_is_lossless_bounded_and_smaller_for_event_data() {
        let root = temporary_directory("replay-pack");
        let _ = fs::remove_dir_all(&root);
        let archive = LocalArchive::new(&root).unwrap();
        let events = replay_events(40);
        let pack = archive.write_replay_pack("2026-12-17", &events).unwrap();
        assert_eq!(pack.object.record_count, events.len());
        assert!(pack.object.byte_length < pack.uncompressed_byte_length);
        assert!(pack.saved_bytes() > 0);
        let restored = archive.read_latest_replay_pack().unwrap().unwrap();
        assert_eq!(restored.events, events);
        assert_eq!(restored.content_sha256, pack.content_sha256);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn latest_replay_pack_prefers_newest_utc_partition_before_record_count() {
        let root = temporary_directory("replay-pack-partition");
        let _ = fs::remove_dir_all(&root);
        let archive = LocalArchive::new(&root).unwrap();
        archive
            .write_replay_pack("2026-12-16", &replay_events(40))
            .unwrap();
        archive
            .write_replay_pack("2026-12-17", &replay_events(3))
            .unwrap();

        let latest = archive.read_latest_replay_pack().unwrap().unwrap();
        assert_eq!(latest.events.len(), 3);
        assert!(
            latest
                .object
                .relative_path
                .to_string_lossy()
                .contains("knowledge_date=2026-12-17")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn entity_replay_pack_is_selective_and_does_not_replace_global_restore() {
        let root = temporary_directory("entity-replay-pack");
        let _ = fs::remove_dir_all(&root);
        let archive = LocalArchive::new(&root).unwrap();
        let events = replay_events(8);
        archive.write_replay_pack("2026-12-17", &events).unwrap();
        archive
            .write_entity_replay_pack(
                "2026-12-17",
                "issuer:COMPRESS",
                "market-observation",
                &events[..3],
            )
            .unwrap();

        let global = archive.read_latest_replay_pack().unwrap().unwrap();
        let entity = archive
            .read_latest_entity_replay_pack("issuer:COMPRESS", "market-observation")
            .unwrap()
            .unwrap();
        assert_eq!(global.events.len(), 8);
        assert_eq!(entity.events.len(), 3);
        assert!(
            entity
                .object
                .relative_path
                .to_string_lossy()
                .contains("entity=issuer_COMPRESS/data_type=market-observation")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replay_decompressor_rejects_truncation_trailing_bytes_and_bombs() {
        let mut packed = lzss_compress(b"repeated repeated repeated repeated").unwrap();
        let last = packed.pop().unwrap();
        assert!(lzss_decompress(&packed).is_err());
        packed.push(last);
        packed.push(0);
        assert!(lzss_decompress(&packed).is_err());

        let mut bomb = REPLAY_PACK_MAGIC.to_vec();
        bomb.extend_from_slice(&((MAX_REPLAY_PACK_BYTES as u64) + 1).to_be_bytes());
        assert!(lzss_decompress(&bomb).is_err());
    }
}
