//! Immutable local archive, event tape, manifests, and audit bundles.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use market_radar_domain::{
    CanonicalEvent, ChangeEnvelope, DomainError, Fingerprints, QualityReport, SourceCheckpoint,
    TAPE_MAGIC, Timestamp, encode_fields, is_sha256_identifier, json_escape, sha256_hex,
};

static TEMPORARY_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredObject {
    pub relative_path: PathBuf,
    pub media_type: String,
    pub byte_length: u64,
    pub sha256: String,
    pub record_count: usize,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageTierCounts {
    pub hot_objects: usize,
    pub warm_objects: usize,
    pub cold_objects: usize,
    pub checkpoint_history: usize,
}

impl LocalArchive {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, DomainError> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self { root })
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
            media_type: "application/vnd.market-radar.fictional-source-v1".to_owned(),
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
        let root = self.root.join("warm/cdc");
        if !root.exists() {
            return Ok(Vec::new());
        }
        collect_extension_files(&root, "mrcdc", &mut paths)?;
        paths.sort();
        paths
            .iter()
            .map(|path| ChangeEnvelope::from_record(&fs::read(path)?))
            .collect()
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
        })
    }

    pub fn write_event_tape(
        &self,
        knowledge_date: &str,
        events: &[CanonicalEvent],
    ) -> Result<StoredObject, DomainError> {
        let mut ordered = events.to_vec();
        ordered.sort_by(|left, right| left.ordering_key().cmp(&right.ordering_key()));
        let mut bytes = TAPE_MAGIC.to_vec();
        for event in &ordered {
            let record = event.to_record();
            let length = u64::try_from(record.len())
                .map_err(|error| DomainError(format!("event record is too large: {error}")))?;
            bytes.extend_from_slice(&length.to_be_bytes());
            bytes.extend_from_slice(&record);
        }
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
        let bytes = fs::read(path)?;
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

    fn temporary_directory(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "market-radar-{label}-{}-{}",
            std::process::id(),
            sha256_hex(label.as_bytes())
        ))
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
}
