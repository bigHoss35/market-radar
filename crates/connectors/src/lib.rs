//! Provider-neutral, evidence-preserving connector contracts.
//!
//! Adapters decode provider payloads into bounded claims or observations. They
//! do not establish network connections, resolve credentials, arbitrate truth,
//! or route orders. Transport remains a separate deployment concern.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use market_radar_archive::{LocalArchive, ObjectStore, Receipt, StoredObject};
use market_radar_domain::{
    CheckStatus, DomainError, QualityCheck, QualityReport, Timestamp, decode_fields, encode_fields,
    json_escape, sha256_hex,
};

const SECURITY_MASTER_MAGIC: &[u8; 8] = b"MRSMV1\0\0";
const SECURITY_MASTER_INDEX_MAGIC: &[u8; 8] = b"MRSMIDX1";
const MAX_SECURITY_MASTER_ENTRIES: usize = 50_000;
const MAX_SECURITY_MASTER_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterDescriptor {
    pub provider_id: String,
    pub source_url: String,
    pub contract_version: String,
    pub capabilities: BTreeSet<String>,
}

pub trait SecurityMasterAdapter: Send + Sync {
    fn descriptor(&self) -> AdapterDescriptor;

    fn decode_claims(&self, bytes: &[u8]) -> Result<Vec<SecurityMasterClaim>, DomainError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityMasterSourceConfig {
    pub version: String,
    pub sec_enabled: bool,
    pub sec_source_url: String,
    pub refresh_interval_hours: u32,
    pub timeout_seconds: u32,
    pub max_bytes: usize,
}

impl SecurityMasterSourceConfig {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let mut values = BTreeMap::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "security-master config line {} lacks '='",
                    index + 1
                ))
            })?;
            if !matches!(
                key,
                "security_master_version"
                    | "sec.enabled"
                    | "sec.source_url"
                    | "sec.refresh_interval_hours"
                    | "sec.timeout_seconds"
                    | "sec.max_bytes"
            ) {
                return Err(DomainError(format!(
                    "unknown security-master config key: {key}"
                )));
            }
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!(
                    "duplicate security-master config key: {key}"
                )));
            }
        }
        let required = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| DomainError(format!("missing security-master config value: {key}")))
        };
        let version = required("security_master_version")?.to_owned();
        if version != "1.0.0" {
            return Err(DomainError(
                "security_master_version must be exactly 1.0.0".to_owned(),
            ));
        }
        let sec_enabled = match required("sec.enabled")? {
            "true" => true,
            "false" => false,
            _ => {
                return Err(DomainError("sec.enabled must be true or false".to_owned()));
            }
        };
        let sec_source_url = required("sec.source_url")?.to_owned();
        if sec_source_url != SecCompanyTickerExchangeAdapter::SOURCE_URL {
            return Err(DomainError(
                "SEC security-master source must use the reviewed fixed destination".to_owned(),
            ));
        }
        let refresh_interval_hours = parse_bounded_u32(
            required("sec.refresh_interval_hours")?,
            "sec.refresh_interval_hours",
            1,
            168,
        )?;
        let timeout_seconds = parse_bounded_u32(
            required("sec.timeout_seconds")?,
            "sec.timeout_seconds",
            5,
            60,
        )?;
        let max_bytes = required("sec.max_bytes")?
            .parse::<usize>()
            .map_err(|error| DomainError(format!("sec.max_bytes must be an integer: {error}")))?;
        if !(1..=MAX_SECURITY_MASTER_BYTES).contains(&max_bytes) {
            return Err(DomainError(
                "sec.max_bytes is outside reviewed bounds".to_owned(),
            ));
        }
        Ok(Self {
            version,
            sec_enabled,
            sec_source_url,
            refresh_interval_hours,
            timeout_seconds,
            max_bytes,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityMasterClaim {
    pub claim_id: String,
    pub issuer_id: String,
    pub security_id: String,
    pub listing_id: String,
    pub symbol_assignment_id: String,
    pub cik: String,
    pub company_name: String,
    pub symbol: String,
    pub exchange: String,
    pub provider_record_id: String,
    pub source_url: String,
    pub raw_artifact_id: String,
    pub receipt_id: String,
}

impl SecurityMasterClaim {
    fn from_sec_row(
        cik: u64,
        name: &str,
        symbol: &str,
        exchange: &str,
    ) -> Result<Self, DomainError> {
        let cik = format!("{cik:010}");
        validate_claim_text(name, 512, "company name")?;
        validate_symbol(symbol)?;
        validate_claim_text(exchange, 64, "exchange")?;
        let identity = encode_fields(&[&cik, name, symbol, exchange]);
        let digest = sha256_hex(&identity);
        Ok(Self {
            claim_id: format!("sha256:{digest}"),
            issuer_id: format!("issuer:sec-cik:{cik}"),
            security_id: format!("security:provider-projection:sec:{digest}"),
            listing_id: format!("listing:provider-projection:sec:{digest}"),
            symbol_assignment_id: format!("symbol-assignment:sec:{digest}"),
            cik,
            company_name: name.to_owned(),
            symbol: symbol.to_owned(),
            exchange: exchange.to_owned(),
            provider_record_id: format!("provider-record:sec:{digest}"),
            source_url: SecCompanyTickerExchangeAdapter::SOURCE_URL.to_owned(),
            raw_artifact_id: String::new(),
            receipt_id: String::new(),
        })
    }

    pub fn fictional(
        issuer_id: String,
        security_id: String,
        listing_id: String,
        company_name: String,
        symbol: String,
        exchange: String,
        source_url: String,
    ) -> Result<Self, DomainError> {
        validate_claim_text(&company_name, 512, "company name")?;
        validate_symbol(&symbol)?;
        validate_claim_text(&exchange, 64, "exchange")?;
        let digest = sha256_hex(&encode_fields(&[
            &issuer_id,
            &security_id,
            &listing_id,
            &company_name,
            &symbol,
            &exchange,
            &source_url,
        ]));
        Ok(Self {
            claim_id: format!("sha256:{digest}"),
            issuer_id,
            security_id,
            listing_id,
            symbol_assignment_id: format!("symbol-assignment:fictional:{digest}"),
            cik: String::new(),
            company_name,
            symbol,
            exchange,
            provider_record_id: format!("provider-record:fictional:{digest}"),
            source_url,
            raw_artifact_id: format!("sha256:{digest}"),
            receipt_id: format!("sha256:{digest}"),
        })
    }

    fn to_record(&self) -> Vec<u8> {
        encode_fields(&[
            &self.claim_id,
            &self.issuer_id,
            &self.security_id,
            &self.listing_id,
            &self.symbol_assignment_id,
            &self.cik,
            &self.company_name,
            &self.symbol,
            &self.exchange,
            &self.provider_record_id,
            &self.source_url,
            &self.raw_artifact_id,
            &self.receipt_id,
        ])
    }

    fn from_record(bytes: &[u8]) -> Result<Self, DomainError> {
        let fields = decode_fields(bytes, 13)?;
        Ok(Self {
            claim_id: fields[0].clone(),
            issuer_id: fields[1].clone(),
            security_id: fields[2].clone(),
            listing_id: fields[3].clone(),
            symbol_assignment_id: fields[4].clone(),
            cik: fields[5].clone(),
            company_name: fields[6].clone(),
            symbol: fields[7].clone(),
            exchange: fields[8].clone(),
            provider_record_id: fields[9].clone(),
            source_url: fields[10].clone(),
            raw_artifact_id: fields[11].clone(),
            receipt_id: fields[12].clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityMasterSnapshot {
    pub snapshot_id: String,
    pub provider_id: String,
    pub source_url: String,
    pub received_at_utc: Timestamp,
    pub computed_at_utc: Timestamp,
    pub raw_artifact_id: String,
    pub receipt_id: String,
    pub duplicate_claim_count: usize,
    pub entries: Vec<SecurityMasterClaim>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityMasterSnapshotMetadata {
    pub provider_id: String,
    pub source_url: String,
    pub received_at_utc: Timestamp,
    pub computed_at_utc: Timestamp,
    pub raw_artifact_id: String,
    pub receipt_id: String,
    pub duplicate_claim_count: usize,
}

impl SecurityMasterSnapshot {
    pub fn new(
        metadata: SecurityMasterSnapshotMetadata,
        mut entries: Vec<SecurityMasterClaim>,
    ) -> Result<Self, DomainError> {
        if entries.is_empty() || entries.len() > MAX_SECURITY_MASTER_ENTRIES {
            return Err(DomainError(
                "security-master entry count is outside reviewed bounds".to_owned(),
            ));
        }
        entries.sort_by(|left, right| {
            (&left.symbol, &left.exchange, &left.cik, &left.claim_id).cmp(&(
                &right.symbol,
                &right.exchange,
                &right.cik,
                &right.claim_id,
            ))
        });
        let entry_ids = entries
            .iter()
            .map(|entry| entry.claim_id.as_str())
            .collect::<Vec<_>>();
        let entry_fingerprint = sha256_hex(&encode_fields(&entry_ids));
        let duplicate_text = metadata.duplicate_claim_count.to_string();
        let snapshot_id = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                &metadata.provider_id,
                &metadata.source_url,
                metadata.received_at_utc.as_str(),
                metadata.computed_at_utc.as_str(),
                &metadata.raw_artifact_id,
                &metadata.receipt_id,
                &duplicate_text,
                &entry_fingerprint,
            ]))
        );
        Ok(Self {
            snapshot_id,
            provider_id: metadata.provider_id,
            source_url: metadata.source_url,
            received_at_utc: metadata.received_at_utc,
            computed_at_utc: metadata.computed_at_utc,
            raw_artifact_id: metadata.raw_artifact_id,
            receipt_id: metadata.receipt_id,
            duplicate_claim_count: metadata.duplicate_claim_count,
            entries,
        })
    }

    #[must_use]
    pub fn to_record(&self) -> Vec<u8> {
        let mut bytes = SECURITY_MASTER_MAGIC.to_vec();
        let duplicate_count = self.duplicate_claim_count.to_string();
        let entry_count = self.entries.len().to_string();
        let header = encode_fields(&[
            &self.snapshot_id,
            &self.provider_id,
            &self.source_url,
            self.received_at_utc.as_str(),
            self.computed_at_utc.as_str(),
            &self.raw_artifact_id,
            &self.receipt_id,
            &duplicate_count,
            &entry_count,
        ]);
        bytes.extend_from_slice(&(header.len() as u64).to_be_bytes());
        bytes.extend_from_slice(&header);
        for entry in &self.entries {
            let record = entry.to_record();
            bytes.extend_from_slice(&(record.len() as u64).to_be_bytes());
            bytes.extend_from_slice(&record);
        }
        bytes
    }

    pub fn from_record(bytes: &[u8]) -> Result<Self, DomainError> {
        if !bytes.starts_with(SECURITY_MASTER_MAGIC) {
            return Err(DomainError(
                "security-master snapshot magic is invalid".to_owned(),
            ));
        }
        let mut cursor = SECURITY_MASTER_MAGIC.len();
        let header = take_length_prefixed(bytes, &mut cursor)?;
        let fields = decode_fields(header, 9)?;
        let duplicate_claim_count = fields[7].parse::<usize>().map_err(|error| {
            DomainError(format!(
                "security-master duplicate count is invalid: {error}"
            ))
        })?;
        let entry_count = fields[8].parse::<usize>().map_err(|error| {
            DomainError(format!("security-master entry count is invalid: {error}"))
        })?;
        if entry_count == 0 || entry_count > MAX_SECURITY_MASTER_ENTRIES {
            return Err(DomainError(
                "security-master entry count is outside reviewed bounds".to_owned(),
            ));
        }
        let mut entries = Vec::with_capacity(entry_count);
        for _ in 0..entry_count {
            entries.push(SecurityMasterClaim::from_record(take_length_prefixed(
                bytes,
                &mut cursor,
            )?)?);
        }
        if cursor != bytes.len() {
            return Err(DomainError(
                "security-master snapshot has trailing bytes".to_owned(),
            ));
        }
        let snapshot = Self {
            snapshot_id: fields[0].clone(),
            provider_id: fields[1].clone(),
            source_url: fields[2].clone(),
            received_at_utc: Timestamp::parse(&fields[3])?,
            computed_at_utc: Timestamp::parse(&fields[4])?,
            raw_artifact_id: fields[5].clone(),
            receipt_id: fields[6].clone(),
            duplicate_claim_count,
            entries,
        };
        let rebuilt = Self::new(
            SecurityMasterSnapshotMetadata {
                provider_id: snapshot.provider_id.clone(),
                source_url: snapshot.source_url.clone(),
                received_at_utc: snapshot.received_at_utc.clone(),
                computed_at_utc: snapshot.computed_at_utc.clone(),
                raw_artifact_id: snapshot.raw_artifact_id.clone(),
                receipt_id: snapshot.receipt_id.clone(),
                duplicate_claim_count: snapshot.duplicate_claim_count,
            },
            snapshot.entries.clone(),
        )?;
        if rebuilt.snapshot_id != snapshot.snapshot_id {
            return Err(DomainError(
                "security-master snapshot fingerprint does not match its content".to_owned(),
            ));
        }
        Ok(snapshot)
    }

    #[must_use]
    pub fn to_json(&self, fictional: bool, query: &str, limit: usize) -> String {
        let normalized_query = query.trim().to_ascii_lowercase();
        let limit = limit.clamp(1, 250);
        let matching = self
            .entries
            .iter()
            .filter(|entry| {
                normalized_query.is_empty()
                    || entry
                        .symbol
                        .to_ascii_lowercase()
                        .contains(&normalized_query)
                    || entry
                        .company_name
                        .to_ascii_lowercase()
                        .contains(&normalized_query)
                    || entry.cik.contains(&normalized_query)
            })
            .take(limit)
            .collect::<Vec<_>>();
        let issuer_count = self
            .entries
            .iter()
            .map(|entry| entry.issuer_id.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        let exchange_count = self
            .entries
            .iter()
            .map(|entry| entry.exchange.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        let entries = matching
            .iter()
            .map(|entry| {
                format!(
                    concat!(
                        "{{\"claim_id\":\"{}\",\"issuer_id\":\"{}\",",
                        "\"security_id\":\"{}\",\"listing_id\":\"{}\",",
                        "\"symbol_assignment_id\":\"{}\",\"cik\":{},",
                        "\"company_name\":\"{}\",\"symbol\":\"{}\",",
                        "\"exchange\":\"{}\",\"truth_status\":",
                        "\"unverified-provider-claim\",\"provider_record_id\":\"{}\"}}"
                    ),
                    entry.claim_id,
                    json_escape(&entry.issuer_id),
                    json_escape(&entry.security_id),
                    json_escape(&entry.listing_id),
                    json_escape(&entry.symbol_assignment_id),
                    if entry.cik.is_empty() {
                        "null".to_owned()
                    } else {
                        format!("\"{}\"", entry.cik)
                    },
                    json_escape(&entry.company_name),
                    json_escape(&entry.symbol),
                    json_escape(&entry.exchange),
                    json_escape(&entry.provider_record_id),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"mode\":\"{}\",\"fictional\":{},\"snapshot_id\":\"{}\",",
                "\"provider_id\":\"{}\",\"source_url\":\"{}\",",
                "\"source_published_at_utc\":null,\"received_at_utc\":\"{}\",",
                "\"computed_at_utc\":\"{}\",\"raw_artifact_id\":\"{}\",",
                "\"receipt_id\":\"{}\",\"truth_status\":",
                "\"provider-claims-not-canonical-truth\",",
                "\"counts\":{{\"entries\":{},\"issuers\":{},\"exchanges\":{},",
                "\"semantic_duplicates\":{},\"returned\":{}}},",
                "\"entries\":[{}]}}\n"
            ),
            if fictional {
                "fictional-seed"
            } else {
                "external-provider-claims"
            },
            fictional,
            self.snapshot_id,
            json_escape(&self.provider_id),
            json_escape(&self.source_url),
            self.received_at_utc,
            self.computed_at_utc,
            self.raw_artifact_id,
            self.receipt_id,
            self.entries.len(),
            issuer_count,
            exchange_count,
            self.duplicate_claim_count,
            matching.len(),
            entries,
        )
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SecCompanyTickerExchangeAdapter;

impl SecCompanyTickerExchangeAdapter {
    pub const SOURCE_URL: &'static str = "https://www.sec.gov/files/company_tickers_exchange.json";
}

impl SecurityMasterAdapter for SecCompanyTickerExchangeAdapter {
    fn descriptor(&self) -> AdapterDescriptor {
        AdapterDescriptor {
            provider_id: "sec-edgar-company-tickers-exchange".to_owned(),
            source_url: Self::SOURCE_URL.to_owned(),
            contract_version: "1.0.0".to_owned(),
            capabilities: ["issuer-name-claim", "ticker-claim", "exchange-claim"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }
    }

    fn decode_claims(&self, bytes: &[u8]) -> Result<Vec<SecurityMasterClaim>, DomainError> {
        if bytes.is_empty() || bytes.len() > MAX_SECURITY_MASTER_BYTES {
            return Err(DomainError(
                "SEC security-master payload is outside reviewed byte bounds".to_owned(),
            ));
        }
        let root = JsonParser::parse(bytes)?;
        let data = root
            .object_value("data")?
            .as_array()
            .ok_or_else(|| DomainError("SEC security-master data must be an array".to_owned()))?;
        if data.is_empty() || data.len() > MAX_SECURITY_MASTER_ENTRIES {
            return Err(DomainError(
                "SEC security-master row count is outside reviewed bounds".to_owned(),
            ));
        }
        data.iter()
            .enumerate()
            .map(|(index, value)| {
                let row = value.as_array().ok_or_else(|| {
                    DomainError(format!(
                        "SEC security-master row {} is not an array",
                        index + 1
                    ))
                })?;
                if row.len() != 4 {
                    return Err(DomainError(format!(
                        "SEC security-master row {} must have four fields",
                        index + 1
                    )));
                }
                let cik = row[0].as_u64().ok_or_else(|| {
                    DomainError(format!(
                        "SEC security-master row {} has invalid CIK",
                        index + 1
                    ))
                })?;
                let name = row[1].as_str().ok_or_else(|| {
                    DomainError(format!(
                        "SEC security-master row {} has invalid company name",
                        index + 1
                    ))
                })?;
                let symbol = row[2].as_str().ok_or_else(|| {
                    DomainError(format!(
                        "SEC security-master row {} has invalid ticker",
                        index + 1
                    ))
                })?;
                let exchange = row[3].as_str().ok_or_else(|| {
                    DomainError(format!(
                        "SEC security-master row {} has invalid exchange",
                        index + 1
                    ))
                })?;
                SecurityMasterClaim::from_sec_row(cik, name, symbol, exchange)
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct SecurityMasterRepository<S> {
    store: S,
}

impl<S: ObjectStore> SecurityMasterRepository<S> {
    #[must_use]
    pub const fn new(store: S) -> Self {
        Self { store }
    }

    pub fn publish(&self, snapshot: &SecurityMasterSnapshot) -> Result<StoredObject, DomainError> {
        let bytes = snapshot.to_record();
        let digest = snapshot.snapshot_id.trim_start_matches("sha256:");
        let key = PathBuf::from(format!(
            "security-master/knowledge_date={}/provider={}/content={}/snapshot.mrsm",
            snapshot.received_at_utc.date(),
            snapshot.provider_id,
            digest
        ));
        let object = self.store.put_immutable_object(
            &key,
            &bytes,
            "application/vnd.market-radar.security-master-v1",
            snapshot.entries.len(),
        )?;
        self.store.verify_stored_object(&object)?;
        let relative_path = object.relative_path.to_string_lossy();
        let byte_length = object.byte_length.to_string();
        let record_count = object.record_count.to_string();
        let mut index = SECURITY_MASTER_INDEX_MAGIC.to_vec();
        index.extend_from_slice(&encode_fields(&[
            &snapshot.snapshot_id,
            &relative_path,
            &object.sha256,
            &byte_length,
            &record_count,
        ]));
        self.store.replace_index(
            Path::new("runtime/security-master/latest.mrsm-index"),
            &index,
        )?;
        Ok(object)
    }

    pub fn load_active(&self) -> Result<Option<SecurityMasterSnapshot>, DomainError> {
        let Some(index) = self
            .store
            .get_object(Path::new("runtime/security-master/latest.mrsm-index"))?
        else {
            return Ok(None);
        };
        if !index.starts_with(SECURITY_MASTER_INDEX_MAGIC) {
            return Err(DomainError(
                "security-master index magic is invalid".to_owned(),
            ));
        }
        let fields = decode_fields(&index[SECURITY_MASTER_INDEX_MAGIC.len()..], 5)?;
        let key = PathBuf::from(&fields[1]);
        let bytes = self
            .store
            .get_object(&key)?
            .ok_or_else(|| DomainError("active security-master snapshot is missing".to_owned()))?;
        let expected_length = fields[3].parse::<usize>().map_err(|error| {
            DomainError(format!("security-master index length is invalid: {error}"))
        })?;
        if bytes.len() != expected_length || sha256_hex(&bytes) != fields[2] {
            return Err(DomainError(
                "active security-master snapshot does not match its index".to_owned(),
            ));
        }
        let snapshot = SecurityMasterSnapshot::from_record(&bytes)?;
        if snapshot.snapshot_id != fields[0] || snapshot.entries.len().to_string() != fields[4] {
            return Err(DomainError(
                "active security-master metadata does not match its index".to_owned(),
            ));
        }
        Ok(Some(snapshot))
    }
}

#[derive(Debug, Clone)]
pub struct SecurityMasterIngestion {
    archive: LocalArchive,
    repository: SecurityMasterRepository<LocalArchive>,
}

#[derive(Debug, Clone)]
pub struct SecurityMasterIngestionOutcome {
    pub receipt: Receipt,
    pub quality_report: QualityReport,
    pub snapshot: SecurityMasterSnapshot,
    pub snapshot_object: StoredObject,
}

impl SecurityMasterIngestion {
    #[must_use]
    pub fn new(archive: LocalArchive) -> Self {
        Self {
            repository: SecurityMasterRepository::new(archive.clone()),
            archive,
        }
    }

    pub fn ingest(
        &self,
        adapter: &dyn SecurityMasterAdapter,
        bytes: &[u8],
        received_at_utc: Timestamp,
    ) -> Result<SecurityMasterIngestionOutcome, DomainError> {
        let descriptor = adapter.descriptor();
        let raw = self.archive.store_raw_with_media_type(
            &received_at_utc,
            &descriptor.provider_id,
            "json",
            "application/json",
            bytes,
        )?;
        let request_id = sha256_hex(&encode_fields(&[
            &descriptor.provider_id,
            &descriptor.source_url,
            received_at_utc.as_str(),
            &raw.sha256,
        ]));
        let receipt_id = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                &request_id,
                &descriptor.provider_id,
                &descriptor.source_url,
                received_at_utc.as_str(),
                &raw.sha256,
            ]))
        );
        let receipt = Receipt {
            receipt_id: receipt_id.clone(),
            request_id,
            connector_id: "security-master-refresh".to_owned(),
            source_id: descriptor.provider_id.clone(),
            source_url: descriptor.source_url.clone(),
            received_at_utc: received_at_utc.clone(),
            raw_sha256: raw.sha256.clone(),
            raw_uri: raw.uri(),
            byte_length: raw.byte_length,
            fictional: false,
        };
        self.archive.write_receipt(&receipt)?;

        let decoded = adapter.decode_claims(bytes);
        let mut checks = vec![quality_check(
            "MR-SM-DATA-001",
            !bytes.is_empty() && bytes.len() <= MAX_SECURITY_MASTER_BYTES,
            "payload is non-empty and within the reviewed byte cap",
            "payload is empty or exceeds the reviewed byte cap",
        )];
        let claims = match decoded {
            Ok(claims) => {
                checks.push(quality_check(
                    "MR-SM-DATA-002",
                    true,
                    "provider payload matches the versioned adapter contract",
                    "",
                ));
                claims
            }
            Err(error) => {
                checks.push(quality_check(
                    "MR-SM-DATA-002",
                    false,
                    "",
                    &format!("provider payload failed validation: {error}"),
                ));
                let report = QualityReport::new(receipt_id, checks);
                self.archive.write_quality_report(
                    &received_at_utc,
                    &descriptor.provider_id,
                    &report,
                )?;
                self.archive.write_quarantine_marker(
                    &received_at_utc,
                    &descriptor.provider_id,
                    &receipt.receipt_id,
                    &report.report_id,
                )?;
                return Err(error);
            }
        };
        let original_claim_count = claims.len();
        let mut deduplicated = BTreeMap::new();
        for mut claim in claims {
            claim.raw_artifact_id = format!("sha256:{}", raw.sha256);
            claim.receipt_id.clone_from(&receipt.receipt_id);
            deduplicated.entry(claim.claim_id.clone()).or_insert(claim);
        }
        let duplicate_claim_count = original_claim_count.saturating_sub(deduplicated.len());
        checks.push(quality_check(
            "MR-SM-SEM-001",
            !deduplicated.is_empty(),
            "every retained row has a CIK, name, ticker, exchange, and stable claim identity",
            "no semantically valid security-master claims were retained",
        ));
        let report = QualityReport::new(receipt.receipt_id.clone(), checks);
        self.archive
            .write_quality_report(&received_at_utc, &descriptor.provider_id, &report)?;
        let computed_at_utc = Timestamp::now_utc()?;
        let snapshot = SecurityMasterSnapshot::new(
            SecurityMasterSnapshotMetadata {
                provider_id: descriptor.provider_id,
                source_url: descriptor.source_url,
                received_at_utc,
                computed_at_utc,
                raw_artifact_id: format!("sha256:{}", raw.sha256),
                receipt_id: receipt.receipt_id.clone(),
                duplicate_claim_count,
            },
            deduplicated.into_values().collect(),
        )?;
        let snapshot_object = self.repository.publish(&snapshot)?;
        Ok(SecurityMasterIngestionOutcome {
            receipt,
            quality_report: report,
            snapshot,
            snapshot_object,
        })
    }
}

pub trait MarketDataAdapter: Send + Sync {
    fn descriptor(&self) -> AdapterDescriptor;

    fn decode_frame(
        &self,
        bytes: &[u8],
        received_at_utc: &Timestamp,
    ) -> Result<Vec<MarketDataObservation>, DomainError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketDataKind {
    Trade,
    Quote,
    TradingStatus,
}

impl MarketDataKind {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Trade => "trade",
            Self::Quote => "quote",
            Self::TradingStatus => "trading-status",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketDataObservation {
    pub observation_id: String,
    pub provider_id: String,
    pub feed: String,
    pub kind: MarketDataKind,
    pub symbol: String,
    pub provider_timestamp_raw: String,
    pub provider_timestamp_utc: Timestamp,
    pub received_at_utc: Timestamp,
    pub provider_message_id: String,
    pub exchange_code: Option<String>,
    pub bid_exchange_code: Option<String>,
    pub ask_exchange_code: Option<String>,
    pub price_micros: Option<i64>,
    pub bid_price_micros: Option<i64>,
    pub ask_price_micros: Option<i64>,
    pub size: Option<u64>,
    pub bid_size: Option<u64>,
    pub ask_size: Option<u64>,
    pub status_code: Option<String>,
    pub status_message: Option<String>,
    pub reason_code: Option<String>,
    pub reason_message: Option<String>,
    pub conditions: Vec<String>,
    pub tape: Option<String>,
    pub raw_frame_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlpacaMarketDataAdapter {
    feed: String,
}

impl AlpacaMarketDataAdapter {
    pub fn new(feed: &str) -> Result<Self, DomainError> {
        if !matches!(feed, "sip" | "iex" | "delayed_sip" | "test") {
            return Err(DomainError(
                "unsupported Alpaca market-data feed".to_owned(),
            ));
        }
        Ok(Self {
            feed: feed.to_owned(),
        })
    }

    fn decode_message(
        &self,
        value: &JsonValue,
        received_at_utc: &Timestamp,
        raw_frame_sha256: &str,
    ) -> Result<Option<MarketDataObservation>, DomainError> {
        let message_type = value.required_string("T")?;
        if matches!(message_type, "success" | "subscription" | "error") {
            return Ok(None);
        }
        let kind = match message_type {
            "t" => MarketDataKind::Trade,
            "q" => MarketDataKind::Quote,
            "s" => MarketDataKind::TradingStatus,
            _ => return Ok(None),
        };
        let symbol = value.required_string("S")?;
        validate_symbol(symbol)?;
        let provider_timestamp_raw = value.required_string("t")?;
        let provider_timestamp_utc = normalize_provider_timestamp(provider_timestamp_raw)?;
        let provider_message_id = match kind {
            MarketDataKind::Trade => value.required_u64("i")?.to_string(),
            MarketDataKind::Quote | MarketDataKind::TradingStatus => format!(
                "sha256:{}",
                sha256_hex(&encode_fields(&[
                    &self.feed,
                    kind.token(),
                    symbol,
                    provider_timestamp_raw,
                    raw_frame_sha256,
                ]))
            ),
        };
        let price_micros = optional_decimal_micros(value, "p")?;
        let bid_price_micros = optional_decimal_micros(value, "bp")?;
        let ask_price_micros = optional_decimal_micros(value, "ap")?;
        let size = value.optional_u64("s")?;
        let bid_size = value.optional_u64("bs")?;
        let ask_size = value.optional_u64("as")?;
        match kind {
            MarketDataKind::Trade if price_micros.is_none() || size.is_none() => {
                return Err(DomainError(
                    "Alpaca trade requires price and size".to_owned(),
                ));
            }
            MarketDataKind::Quote
                if bid_price_micros.is_none()
                    || ask_price_micros.is_none()
                    || bid_size.is_none()
                    || ask_size.is_none() =>
            {
                return Err(DomainError(
                    "Alpaca quote requires both prices and sizes".to_owned(),
                ));
            }
            MarketDataKind::TradingStatus if value.optional_string("sc")?.is_none() => {
                return Err(DomainError(
                    "Alpaca trading status requires a status code".to_owned(),
                ));
            }
            _ => {}
        }
        let exchange_code = value.optional_string("x")?.map(str::to_owned);
        let bid_exchange_code = value.optional_string("bx")?.map(str::to_owned);
        let ask_exchange_code = value.optional_string("ax")?.map(str::to_owned);
        let status_code = value.optional_string("sc")?.map(str::to_owned);
        let status_message = value.optional_string("sm")?.map(str::to_owned);
        let reason_code = value.optional_string("rc")?.map(str::to_owned);
        let reason_message = value.optional_string("rm")?.map(str::to_owned);
        let tape = value.optional_string("z")?.map(str::to_owned);
        let conditions = value.optional_string_array("c")?;
        let identity = encode_fields(&[
            "alpaca-market-data",
            &self.feed,
            kind.token(),
            symbol,
            provider_timestamp_raw,
            &provider_message_id,
            raw_frame_sha256,
        ]);
        Ok(Some(MarketDataObservation {
            observation_id: format!("sha256:{}", sha256_hex(&identity)),
            provider_id: "alpaca-market-data".to_owned(),
            feed: self.feed.clone(),
            kind,
            symbol: symbol.to_owned(),
            provider_timestamp_raw: provider_timestamp_raw.to_owned(),
            provider_timestamp_utc,
            received_at_utc: received_at_utc.clone(),
            provider_message_id,
            exchange_code,
            bid_exchange_code,
            ask_exchange_code,
            price_micros,
            bid_price_micros,
            ask_price_micros,
            size,
            bid_size,
            ask_size,
            status_code,
            status_message,
            reason_code,
            reason_message,
            conditions,
            tape,
            raw_frame_sha256: raw_frame_sha256.to_owned(),
        }))
    }
}

impl MarketDataAdapter for AlpacaMarketDataAdapter {
    fn descriptor(&self) -> AdapterDescriptor {
        AdapterDescriptor {
            provider_id: "alpaca-market-data".to_owned(),
            source_url: format!("wss://stream.data.alpaca.markets/v2/{}", self.feed),
            contract_version: "stocks-v2-2026-11".to_owned(),
            capabilities: ["trade", "quote", "trading-status"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }
    }

    fn decode_frame(
        &self,
        bytes: &[u8],
        received_at_utc: &Timestamp,
    ) -> Result<Vec<MarketDataObservation>, DomainError> {
        if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
            return Err(DomainError(
                "market-data frame is outside reviewed byte bounds".to_owned(),
            ));
        }
        let frame = JsonParser::parse(bytes)?;
        let messages = frame
            .as_array()
            .ok_or_else(|| DomainError("Alpaca frame must be a JSON array".to_owned()))?;
        if messages.len() > 10_000 {
            return Err(DomainError(
                "Alpaca frame exceeds the reviewed message cap".to_owned(),
            ));
        }
        let raw_frame_sha256 = format!("sha256:{}", sha256_hex(bytes));
        let mut observations = Vec::new();
        for message in messages {
            if let Some(observation) =
                self.decode_message(message, received_at_utc, &raw_frame_sha256)?
            {
                observations.push(observation);
            }
        }
        Ok(observations)
    }
}

fn normalize_provider_timestamp(value: &str) -> Result<Timestamp, DomainError> {
    let Some(without_z) = value.strip_suffix('Z') else {
        return Err(DomainError(
            "provider timestamp must be an RFC 3339 UTC value".to_owned(),
        ));
    };
    let normalized = match without_z.split_once('.') {
        Some((base, fractional)) => {
            if fractional.is_empty() || !fractional.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(DomainError(
                    "provider timestamp fractional seconds are invalid".to_owned(),
                ));
            }
            let mut millis = fractional.chars().take(3).collect::<String>();
            while millis.len() < 3 {
                millis.push('0');
            }
            format!("{base}.{millis}Z")
        }
        None => format!("{without_z}.000Z"),
    };
    Timestamp::parse(&normalized)
}

fn optional_decimal_micros(value: &JsonValue, key: &str) -> Result<Option<i64>, DomainError> {
    value
        .optional_number(key)?
        .map(decimal_to_micros)
        .transpose()
}

fn decimal_to_micros(value: &str) -> Result<i64, DomainError> {
    if value.contains('e') || value.contains('E') {
        return Err(DomainError(
            "market price cannot use exponent notation".to_owned(),
        ));
    }
    let negative = value.starts_with('-');
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (whole, fractional) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fractional.len() > 6
        || !fractional.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(DomainError("market price has invalid precision".to_owned()));
    }
    let whole = whole
        .parse::<i64>()
        .map_err(|error| DomainError(format!("market price is invalid: {error}")))?;
    let mut fractional = fractional.to_owned();
    while fractional.len() < 6 {
        fractional.push('0');
    }
    let fractional = if fractional.is_empty() {
        0
    } else {
        fractional
            .parse::<i64>()
            .map_err(|error| DomainError(format!("market price is invalid: {error}")))?
    };
    let micros = whole
        .checked_mul(1_000_000)
        .and_then(|scaled| scaled.checked_add(fractional))
        .ok_or_else(|| DomainError("market price overflows integer money".to_owned()))?;
    Ok(if negative { -micros } else { micros })
}

fn validate_claim_text(value: &str, max_length: usize, label: &str) -> Result<(), DomainError> {
    if value.trim().is_empty()
        || value.len() > max_length
        || value.chars().any(|character| character.is_control())
    {
        return Err(DomainError(format!("{label} violates the text contract")));
    }
    Ok(())
}

fn parse_bounded_u32(
    value: &str,
    label: &str,
    minimum: u32,
    maximum: u32,
) -> Result<u32, DomainError> {
    let value = value
        .parse::<u32>()
        .map_err(|error| DomainError(format!("{label} must be an integer: {error}")))?;
    if !(minimum..=maximum).contains(&value) {
        return Err(DomainError(format!("{label} is outside reviewed bounds")));
    }
    Ok(value)
}

fn validate_symbol(value: &str) -> Result<(), DomainError> {
    if value.is_empty()
        || value.len() > 32
        || !value.bytes().all(|byte| {
            byte.is_ascii_uppercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
    {
        return Err(DomainError(
            "ticker symbol violates the identifier contract".to_owned(),
        ));
    }
    Ok(())
}

fn quality_check(control_id: &str, passed: bool, success: &str, failure: &str) -> QualityCheck {
    QualityCheck {
        control_id: control_id.to_owned(),
        status: if passed {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        message: if passed { success } else { failure }.to_owned(),
    }
}

fn take_length_prefixed<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a [u8], DomainError> {
    let length_end = cursor
        .checked_add(8)
        .ok_or_else(|| DomainError("security-master record offset overflow".to_owned()))?;
    let length_bytes = bytes
        .get(*cursor..length_end)
        .ok_or_else(|| DomainError("security-master record is truncated".to_owned()))?;
    let length =
        usize::try_from(u64::from_be_bytes(length_bytes.try_into().map_err(
            |_| DomainError("security-master length is invalid".to_owned()),
        )?))
        .map_err(|error| DomainError(format!("security-master length is too large: {error}")))?;
    let end = length_end
        .checked_add(length)
        .ok_or_else(|| DomainError("security-master record length overflow".to_owned()))?;
    let record = bytes
        .get(length_end..end)
        .ok_or_else(|| DomainError("security-master record is truncated".to_owned()))?;
    *cursor = end;
    Ok(record)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonValue {
    Null,
    Bool,
    Number(String),
    String(String),
    Array(Vec<Self>),
    Object(BTreeMap<String, Self>),
}

impl JsonValue {
    fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(value) => Some(value),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(value) => value.parse().ok(),
            _ => None,
        }
    }

    fn object_value(&self, key: &str) -> Result<&Self, DomainError> {
        match self {
            Self::Object(values) => values
                .get(key)
                .ok_or_else(|| DomainError(format!("JSON object is missing {key}"))),
            _ => Err(DomainError("JSON value is not an object".to_owned())),
        }
    }

    fn required_string(&self, key: &str) -> Result<&str, DomainError> {
        self.object_value(key)?
            .as_str()
            .ok_or_else(|| DomainError(format!("JSON field {key} must be a string")))
    }

    fn optional_string(&self, key: &str) -> Result<Option<&str>, DomainError> {
        match self {
            Self::Object(values) => match values.get(key) {
                None | Some(Self::Null) => Ok(None),
                Some(Self::String(value)) => Ok(Some(value)),
                Some(_) => Err(DomainError(format!("JSON field {key} must be a string"))),
            },
            _ => Err(DomainError("JSON value is not an object".to_owned())),
        }
    }

    fn required_u64(&self, key: &str) -> Result<u64, DomainError> {
        self.object_value(key)?
            .as_u64()
            .ok_or_else(|| DomainError(format!("JSON field {key} must be an unsigned integer")))
    }

    fn optional_u64(&self, key: &str) -> Result<Option<u64>, DomainError> {
        match self {
            Self::Object(values) => match values.get(key) {
                None | Some(Self::Null) => Ok(None),
                Some(value) => value.as_u64().map(Some).ok_or_else(|| {
                    DomainError(format!("JSON field {key} must be an unsigned integer"))
                }),
            },
            _ => Err(DomainError("JSON value is not an object".to_owned())),
        }
    }

    fn optional_number(&self, key: &str) -> Result<Option<&str>, DomainError> {
        match self {
            Self::Object(values) => match values.get(key) {
                None | Some(Self::Null) => Ok(None),
                Some(Self::Number(value)) => Ok(Some(value)),
                Some(_) => Err(DomainError(format!("JSON field {key} must be a number"))),
            },
            _ => Err(DomainError("JSON value is not an object".to_owned())),
        }
    }

    fn optional_string_array(&self, key: &str) -> Result<Vec<String>, DomainError> {
        match self {
            Self::Object(values) => match values.get(key) {
                None | Some(Self::Null) => Ok(Vec::new()),
                Some(Self::Array(values)) => values
                    .iter()
                    .map(|value| {
                        value.as_str().map(str::to_owned).ok_or_else(|| {
                            DomainError(format!("JSON field {key} must contain strings"))
                        })
                    })
                    .collect(),
                Some(_) => Err(DomainError(format!("JSON field {key} must be an array"))),
            },
            _ => Err(DomainError("JSON value is not an object".to_owned())),
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> JsonParser<'a> {
    fn parse(bytes: &'a [u8]) -> Result<JsonValue, DomainError> {
        std::str::from_utf8(bytes)
            .map_err(|_| DomainError("JSON payload is not valid UTF-8".to_owned()))?;
        let mut parser = Self { bytes, cursor: 0 };
        let value = parser.value(0)?;
        parser.whitespace();
        if parser.cursor != bytes.len() {
            return Err(DomainError("JSON payload has trailing content".to_owned()));
        }
        Ok(value)
    }

    fn value(&mut self, depth: usize) -> Result<JsonValue, DomainError> {
        if depth > 32 {
            return Err(DomainError(
                "JSON nesting exceeds the reviewed limit".to_owned(),
            ));
        }
        self.whitespace();
        match self.peek() {
            Some(b'"') => self.string().map(JsonValue::String),
            Some(b'[') => self.array(depth + 1),
            Some(b'{') => self.object(depth + 1),
            Some(b't') => self.literal(b"true", JsonValue::Bool),
            Some(b'f') => self.literal(b"false", JsonValue::Bool),
            Some(b'n') => self.literal(b"null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.number().map(JsonValue::Number),
            _ => Err(DomainError(
                "JSON payload contains an invalid value".to_owned(),
            )),
        }
    }

    fn array(&mut self, depth: usize) -> Result<JsonValue, DomainError> {
        self.expect(b'[')?;
        self.whitespace();
        let mut values = Vec::new();
        if self.consume(b']') {
            return Ok(JsonValue::Array(values));
        }
        loop {
            values.push(self.value(depth)?);
            self.whitespace();
            if self.consume(b']') {
                break;
            }
            self.expect(b',')?;
        }
        Ok(JsonValue::Array(values))
    }

    fn object(&mut self, depth: usize) -> Result<JsonValue, DomainError> {
        self.expect(b'{')?;
        self.whitespace();
        let mut values = BTreeMap::new();
        if self.consume(b'}') {
            return Ok(JsonValue::Object(values));
        }
        loop {
            self.whitespace();
            let key = self.string()?;
            self.whitespace();
            self.expect(b':')?;
            let value = self.value(depth)?;
            if values.insert(key, value).is_some() {
                return Err(DomainError(
                    "JSON object contains a duplicate key".to_owned(),
                ));
            }
            self.whitespace();
            if self.consume(b'}') {
                break;
            }
            self.expect(b',')?;
        }
        Ok(JsonValue::Object(values))
    }

    fn string(&mut self) -> Result<String, DomainError> {
        self.expect(b'"')?;
        let mut value = String::new();
        loop {
            let byte = self
                .next()
                .ok_or_else(|| DomainError("JSON string is truncated".to_owned()))?;
            match byte {
                b'"' => return Ok(value),
                b'\\' => {
                    let escape = self
                        .next()
                        .ok_or_else(|| DomainError("JSON escape is truncated".to_owned()))?;
                    match escape {
                        b'"' => value.push('"'),
                        b'\\' => value.push('\\'),
                        b'/' => value.push('/'),
                        b'b' => value.push('\u{0008}'),
                        b'f' => value.push('\u{000c}'),
                        b'n' => value.push('\n'),
                        b'r' => value.push('\r'),
                        b't' => value.push('\t'),
                        b'u' => value.push(self.unicode_escape()?),
                        _ => return Err(DomainError("JSON escape is invalid".to_owned())),
                    }
                }
                0..=31 => {
                    return Err(DomainError(
                        "JSON string contains a control byte".to_owned(),
                    ));
                }
                byte if byte.is_ascii() => value.push(char::from(byte)),
                _ => {
                    let start = self.cursor - 1;
                    let text = std::str::from_utf8(&self.bytes[start..])
                        .map_err(|_| DomainError("JSON string is not valid UTF-8".to_owned()))?;
                    let character = text
                        .chars()
                        .next()
                        .ok_or_else(|| DomainError("JSON string is truncated".to_owned()))?;
                    self.cursor = start + character.len_utf8();
                    value.push(character);
                }
            }
        }
    }

    fn unicode_escape(&mut self) -> Result<char, DomainError> {
        let end = self
            .cursor
            .checked_add(4)
            .ok_or_else(|| DomainError("JSON unicode escape overflow".to_owned()))?;
        let digits = self
            .bytes
            .get(self.cursor..end)
            .ok_or_else(|| DomainError("JSON unicode escape is truncated".to_owned()))?;
        let digits = std::str::from_utf8(digits)
            .map_err(|_| DomainError("JSON unicode escape is invalid".to_owned()))?;
        let code = u32::from_str_radix(digits, 16)
            .map_err(|_| DomainError("JSON unicode escape is invalid".to_owned()))?;
        self.cursor = end;
        char::from_u32(code)
            .ok_or_else(|| DomainError("JSON unicode escape is unsupported".to_owned()))
    }

    fn number(&mut self) -> Result<String, DomainError> {
        let start = self.cursor;
        self.consume(b'-');
        match self.peek() {
            Some(b'0') => {
                self.cursor += 1;
            }
            Some(b'1'..=b'9') => {
                self.cursor += 1;
                while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                    self.cursor += 1;
                }
            }
            _ => return Err(DomainError("JSON number is invalid".to_owned())),
        }
        if self.consume(b'.') {
            let fraction_start = self.cursor;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.cursor += 1;
            }
            if fraction_start == self.cursor {
                return Err(DomainError("JSON number fraction is invalid".to_owned()));
            }
        }
        if self.peek().is_some_and(|byte| matches!(byte, b'e' | b'E')) {
            self.cursor += 1;
            if self.peek().is_some_and(|byte| matches!(byte, b'+' | b'-')) {
                self.cursor += 1;
            }
            let exponent_start = self.cursor;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.cursor += 1;
            }
            if exponent_start == self.cursor {
                return Err(DomainError("JSON number exponent is invalid".to_owned()));
            }
        }
        std::str::from_utf8(&self.bytes[start..self.cursor])
            .map(str::to_owned)
            .map_err(|_| DomainError("JSON number is not valid UTF-8".to_owned()))
    }

    fn literal(&mut self, expected: &[u8], value: JsonValue) -> Result<JsonValue, DomainError> {
        let end = self
            .cursor
            .checked_add(expected.len())
            .ok_or_else(|| DomainError("JSON literal overflow".to_owned()))?;
        if self.bytes.get(self.cursor..end) != Some(expected) {
            return Err(DomainError("JSON literal is invalid".to_owned()));
        }
        self.cursor = end;
        Ok(value)
    }

    fn whitespace(&mut self) {
        while self
            .peek()
            .is_some_and(|byte| matches!(byte, b' ' | b'\n' | b'\r' | b'\t'))
        {
            self.cursor += 1;
        }
    }

    fn expect(&mut self, expected: u8) -> Result<(), DomainError> {
        if self.consume(expected) {
            Ok(())
        } else {
            Err(DomainError("JSON punctuation is invalid".to_owned()))
        }
    }

    fn consume(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.cursor).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let value = self.peek()?;
        self.cursor += 1;
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temporary_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "market-radar-connectors-{label}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn sec_claims_are_deduplicated_stored_and_restorable() {
        let root = temporary_root("security-master");
        let archive = LocalArchive::new(&root).unwrap();
        let ingestion = SecurityMasterIngestion::new(archive.clone());
        let bytes = br#"{"data":[[320193,"Apple Inc.","AAPL","Nasdaq"],[320193,"Apple Inc.","AAPL","Nasdaq"],[789019,"MICROSOFT CORP","MSFT","Nasdaq"]]}"#;
        let outcome = ingestion
            .ingest(
                &SecCompanyTickerExchangeAdapter,
                bytes,
                Timestamp::parse("2026-12-18T15:00:00Z").unwrap(),
            )
            .unwrap();
        assert_eq!(outcome.snapshot.entries.len(), 2);
        assert_eq!(outcome.snapshot.duplicate_claim_count, 1);
        assert!(!outcome.receipt.fictional);
        assert!(outcome.quality_report.conforms());
        assert!(
            outcome
                .snapshot_object
                .relative_path
                .starts_with("security-master")
        );
        let restored = SecurityMasterRepository::new(archive)
            .load_active()
            .unwrap()
            .unwrap();
        assert_eq!(restored, outcome.snapshot);
        assert!(restored.to_json(false, "AAPL", 10).contains("Apple Inc."));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_security_master_is_receipted_then_quarantined() {
        let root = temporary_root("quarantine");
        let archive = LocalArchive::new(&root).unwrap();
        let ingestion = SecurityMasterIngestion::new(archive);
        assert!(
            ingestion
                .ingest(
                    &SecCompanyTickerExchangeAdapter,
                    br#"{"data":[[1,"Bad","lower","NYSE"]]}"#,
                    Timestamp::parse("2026-12-18T15:00:00Z").unwrap(),
                )
                .is_err()
        );
        assert!(root.join("receipts").exists());
        assert!(root.join("quarantine").exists());
        assert!(
            !root
                .join("runtime/security-master/latest.mrsm-index")
                .exists()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn alpaca_adapter_preserves_provider_and_receipt_times() {
        let adapter = AlpacaMarketDataAdapter::new("sip").unwrap();
        let received = Timestamp::parse("2026-12-18T15:51:45.999Z").unwrap();
        let frame = br#"[{"T":"t","i":96921,"S":"AAPL","x":"D","p":126.55,"s":1,"t":"2021-02-22T15:51:44.208Z","c":["@","I"],"z":"C"},{"T":"q","S":"AMD","bx":"U","bp":87.66,"bs":1,"ax":"Q","ap":87.68,"as":4,"t":"2021-02-22T15:51:45.335689322Z","c":["R"],"z":"C"},{"T":"s","S":"AAPL","sc":"H","sm":"Trading Halt","rc":"T12","rm":"Information requested","t":"2021-02-22T15:52:00Z","z":"C"}]"#;
        let observations = adapter.decode_frame(frame, &received).unwrap();
        assert_eq!(observations.len(), 3);
        assert_eq!(observations[0].price_micros, Some(126_550_000));
        assert_eq!(observations[1].bid_price_micros, Some(87_660_000));
        assert_eq!(
            observations[1].provider_timestamp_utc.as_str(),
            "2021-02-22T15:51:45.335Z"
        );
        assert_eq!(observations[2].status_code.as_deref(), Some("H"));
        assert!(
            observations
                .iter()
                .all(|value| value.received_at_utc == received)
        );
    }

    #[test]
    fn unsupported_messages_are_ignored_but_invalid_market_rows_fail_closed() {
        let adapter = AlpacaMarketDataAdapter::new("iex").unwrap();
        let received = Timestamp::parse("2026-12-18T15:51:45Z").unwrap();
        assert!(
            adapter
                .decode_frame(br#"[{"T":"success","msg":"connected"}]"#, &received)
                .unwrap()
                .is_empty()
        );
        assert!(
            adapter
                .decode_frame(
                    br#"[{"T":"q","S":"AMD","bp":87.66,"t":"2021-02-22T15:51:45Z"}]"#,
                    &received,
                )
                .is_err()
        );
    }

    #[test]
    fn security_master_config_is_fixed_destination_and_bounded() {
        let config = SecurityMasterSourceConfig::parse(concat!(
            "security_master_version=1.0.0\n",
            "sec.enabled=true\n",
            "sec.source_url=https://www.sec.gov/files/company_tickers_exchange.json\n",
            "sec.refresh_interval_hours=24\n",
            "sec.timeout_seconds=20\n",
            "sec.max_bytes=2097152\n",
        ))
        .unwrap();
        assert!(config.sec_enabled);
        assert_eq!(config.refresh_interval_hours, 24);
        assert!(
            SecurityMasterSourceConfig::parse(concat!(
                "security_master_version=1.0.0\n",
                "sec.enabled=true\n",
                "sec.source_url=https://example.com/redirect\n",
                "sec.refresh_interval_hours=24\n",
                "sec.timeout_seconds=20\n",
                "sec.max_bytes=2097152\n",
            ))
            .is_err()
        );
    }
}
