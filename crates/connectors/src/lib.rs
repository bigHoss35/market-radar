//! Provider-neutral, evidence-preserving connector contracts.
//!
//! Adapters decode provider payloads into bounded claims or observations. They
//! do not establish network connections, resolve credentials, arbitrate truth,
//! or route orders. Transport remains a separate deployment concern.

use std::collections::VecDeque;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use market_radar_archive::{LocalArchive, ObjectStore, Receipt, StoredObject};
use market_radar_domain::{
    CanonicalEvent, ChangeEnvelope, ChangeOperation, CheckStatus, DomainError, EventDraft,
    Fingerprints, ObservationKind, QualityCheck, QualityReport, Timestamp, decode_fields,
    encode_fields, json_escape, sha256_hex, utc_date_day_number,
};
use market_radar_secrets::AlpacaCredentialPair;

const SECURITY_MASTER_MAGIC: &[u8; 8] = b"MRSMV1\0\0";
const SECURITY_MASTER_V2_MAGIC: &[u8; 8] = b"MRSMV2\0\0";
const SECURITY_MASTER_INDEX_MAGIC: &[u8; 8] = b"MRSMIDX1";
const SECURITY_MASTER_CATALOG_MAGIC: &[u8; 8] = b"MRSMCAT1";
const MAX_SECURITY_MASTER_ENTRIES: usize = 100_000;
const MAX_SECURITY_MASTER_BYTES: usize = 16 * 1024 * 1024;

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
    pub sec_refresh_interval_hours: u32,
    pub sec_timeout_seconds: u32,
    pub sec_max_bytes: usize,
    pub alpaca_enabled: bool,
    pub alpaca_source_url: String,
    pub alpaca_refresh_interval_hours: u32,
    pub alpaca_retry_interval_minutes: u32,
    pub alpaca_timeout_seconds: u32,
    pub alpaca_max_bytes: usize,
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
                    | "alpaca.enabled"
                    | "alpaca.source_url"
                    | "alpaca.refresh_interval_hours"
                    | "alpaca.retry_interval_minutes"
                    | "alpaca.timeout_seconds"
                    | "alpaca.max_bytes"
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
        if version != "2.0.0" {
            return Err(DomainError(
                "security_master_version must be exactly 2.0.0".to_owned(),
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
        let sec_refresh_interval_hours = parse_bounded_u32(
            required("sec.refresh_interval_hours")?,
            "sec.refresh_interval_hours",
            1,
            168,
        )?;
        let sec_timeout_seconds = parse_bounded_u32(
            required("sec.timeout_seconds")?,
            "sec.timeout_seconds",
            5,
            60,
        )?;
        let sec_max_bytes = required("sec.max_bytes")?
            .parse::<usize>()
            .map_err(|error| DomainError(format!("sec.max_bytes must be an integer: {error}")))?;
        if !(1..=4 * 1024 * 1024).contains(&sec_max_bytes) {
            return Err(DomainError(
                "sec.max_bytes is outside reviewed bounds".to_owned(),
            ));
        }
        let alpaca_enabled = parse_config_bool(required("alpaca.enabled")?, "alpaca.enabled")?;
        let alpaca_source_url = required("alpaca.source_url")?.to_owned();
        if alpaca_source_url != AlpacaAssetAdapter::SOURCE_URL {
            return Err(DomainError(
                "Alpaca asset source must use the reviewed paper-only destination".to_owned(),
            ));
        }
        let alpaca_refresh_interval_hours = parse_bounded_u32(
            required("alpaca.refresh_interval_hours")?,
            "alpaca.refresh_interval_hours",
            1,
            168,
        )?;
        let alpaca_retry_interval_minutes = parse_bounded_u32(
            required("alpaca.retry_interval_minutes")?,
            "alpaca.retry_interval_minutes",
            5,
            1440,
        )?;
        let alpaca_timeout_seconds = parse_bounded_u32(
            required("alpaca.timeout_seconds")?,
            "alpaca.timeout_seconds",
            5,
            60,
        )?;
        let alpaca_max_bytes = required("alpaca.max_bytes")?
            .parse::<usize>()
            .map_err(|error| {
                DomainError(format!("alpaca.max_bytes must be an integer: {error}"))
            })?;
        if !(1024..=MAX_SECURITY_MASTER_BYTES).contains(&alpaca_max_bytes) {
            return Err(DomainError(
                "alpaca.max_bytes is outside reviewed bounds".to_owned(),
            ));
        }
        Ok(Self {
            version,
            sec_enabled,
            sec_source_url,
            sec_refresh_interval_hours,
            sec_timeout_seconds,
            sec_max_bytes,
            alpaca_enabled,
            alpaca_source_url,
            alpaca_refresh_interval_hours,
            alpaca_retry_interval_minutes,
            alpaca_timeout_seconds,
            alpaca_max_bytes,
        })
    }
}

fn parse_config_bool(value: &str, key: &str) -> Result<bool, DomainError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(DomainError(format!("{key} must be true or false"))),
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
    pub asset_id: String,
    pub asset_class: String,
    pub asset_status: String,
    pub tradable: Option<bool>,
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
            asset_id: String::new(),
            asset_class: String::new(),
            asset_status: String::new(),
            tradable: None,
            provider_record_id: format!("provider-record:sec:{digest}"),
            source_url: SecCompanyTickerExchangeAdapter::SOURCE_URL.to_owned(),
            raw_artifact_id: String::new(),
            receipt_id: String::new(),
        })
    }

    fn from_alpaca_asset(
        asset_id: &str,
        asset_class: &str,
        name: &str,
        symbol: &str,
        exchange: &str,
        asset_status: &str,
        tradable: bool,
    ) -> Result<Self, DomainError> {
        validate_alpaca_asset_id(asset_id)?;
        validate_claim_text(name, 512, "asset name")?;
        validate_symbol(symbol)?;
        validate_claim_text(exchange, 64, "asset exchange")?;
        if asset_class != "us_equity" {
            return Err(DomainError(
                "Alpaca asset class must be us_equity for this reviewed source".to_owned(),
            ));
        }
        if !matches!(asset_status, "active" | "inactive") {
            return Err(DomainError("Alpaca asset status is invalid".to_owned()));
        }
        let tradable_text = if tradable { "true" } else { "false" };
        let digest = sha256_hex(&encode_fields(&[
            asset_id,
            asset_class,
            name,
            symbol,
            exchange,
            asset_status,
            tradable_text,
        ]));
        Ok(Self {
            claim_id: format!("sha256:{digest}"),
            issuer_id: format!("issuer:provider-projection:alpaca:{asset_id}"),
            security_id: format!("security:alpaca-asset:{asset_id}"),
            listing_id: format!("listing:alpaca-asset:{asset_id}"),
            symbol_assignment_id: format!("symbol-assignment:alpaca:{digest}"),
            cik: String::new(),
            company_name: name.to_owned(),
            symbol: symbol.to_owned(),
            exchange: exchange.to_owned(),
            asset_id: asset_id.to_owned(),
            asset_class: asset_class.to_owned(),
            asset_status: asset_status.to_owned(),
            tradable: Some(tradable),
            provider_record_id: format!("provider-record:alpaca-asset:{asset_id}"),
            source_url: AlpacaAssetAdapter::SOURCE_URL.to_owned(),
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
            asset_id: String::new(),
            asset_class: "us_equity".to_owned(),
            asset_status: "fictional".to_owned(),
            tradable: None,
            provider_record_id: format!("provider-record:fictional:{digest}"),
            source_url,
            raw_artifact_id: format!("sha256:{digest}"),
            receipt_id: format!("sha256:{digest}"),
        })
    }

    fn to_record(&self) -> Vec<u8> {
        let tradable = self
            .tradable
            .map_or("", |value| if value { "true" } else { "false" });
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
            &self.asset_id,
            &self.asset_class,
            &self.asset_status,
            tradable,
            &self.provider_record_id,
            &self.source_url,
            &self.raw_artifact_id,
            &self.receipt_id,
        ])
    }

    fn from_record(bytes: &[u8], version: u8) -> Result<Self, DomainError> {
        let fields = decode_fields(bytes, if version == 1 { 13 } else { 17 })?;
        let (asset_id, asset_class, asset_status, tradable, provider_offset) = if version == 1 {
            (String::new(), String::new(), String::new(), None, 9)
        } else {
            let tradable = match fields[12].as_str() {
                "" => None,
                "true" => Some(true),
                "false" => Some(false),
                _ => {
                    return Err(DomainError(
                        "security-master tradable value is invalid".to_owned(),
                    ));
                }
            };
            (
                fields[9].clone(),
                fields[10].clone(),
                fields[11].clone(),
                tradable,
                13,
            )
        };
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
            asset_id,
            asset_class,
            asset_status,
            tradable,
            provider_record_id: fields[provider_offset].clone(),
            source_url: fields[provider_offset + 1].clone(),
            raw_artifact_id: fields[provider_offset + 2].clone(),
            receipt_id: fields[provider_offset + 3].clone(),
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
        let mut bytes = SECURITY_MASTER_V2_MAGIC.to_vec();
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
        let version = if bytes.starts_with(SECURITY_MASTER_MAGIC) {
            1
        } else if bytes.starts_with(SECURITY_MASTER_V2_MAGIC) {
            2
        } else {
            return Err(DomainError(
                "security-master snapshot magic is invalid".to_owned(),
            ));
        };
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
            entries.push(SecurityMasterClaim::from_record(
                take_length_prefixed(bytes, &mut cursor)?,
                version,
            )?);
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
                        "\"exchange\":\"{}\",\"asset_id\":{},",
                        "\"asset_class\":{},\"asset_status\":{},\"tradable\":{},",
                        "\"provider_id\":\"{}\",\"source_claim_count\":1,",
                        "\"providers\":[\"{}\"],\"conflict_count\":0,",
                        "\"truth_status\":",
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
                    option_nonempty_string_json(&entry.asset_id),
                    option_nonempty_string_json(&entry.asset_class),
                    option_nonempty_string_json(&entry.asset_status),
                    entry
                        .tradable
                        .map_or("null".to_owned(), |value| value.to_string()),
                    json_escape(&self.provider_id),
                    json_escape(&self.provider_id),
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

#[derive(Debug, Clone, Copy, Default)]
pub struct AlpacaAssetAdapter;

impl AlpacaAssetAdapter {
    pub const SOURCE_URL: &'static str =
        "https://paper-api.alpaca.markets/v2/assets?status=active&asset_class=us_equity";
}

impl SecurityMasterAdapter for AlpacaAssetAdapter {
    fn descriptor(&self) -> AdapterDescriptor {
        AdapterDescriptor {
            provider_id: "alpaca-paper-assets".to_owned(),
            source_url: Self::SOURCE_URL.to_owned(),
            contract_version: "trading-assets-v2-2026-12".to_owned(),
            capabilities: [
                "stable-asset-id-claim",
                "asset-class-claim",
                "asset-name-claim",
                "ticker-claim",
                "exchange-claim",
                "asset-status-claim",
                "tradability-claim",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        }
    }

    fn decode_claims(&self, bytes: &[u8]) -> Result<Vec<SecurityMasterClaim>, DomainError> {
        if bytes.is_empty() || bytes.len() > MAX_SECURITY_MASTER_BYTES {
            return Err(DomainError(
                "Alpaca asset payload is outside reviewed byte bounds".to_owned(),
            ));
        }
        let root = JsonParser::parse(bytes)?;
        let assets = root
            .as_array()
            .ok_or_else(|| DomainError("Alpaca asset payload must be an array".to_owned()))?;
        if assets.is_empty() || assets.len() > MAX_SECURITY_MASTER_ENTRIES {
            return Err(DomainError(
                "Alpaca asset count is outside reviewed bounds".to_owned(),
            ));
        }
        assets
            .iter()
            .enumerate()
            .map(|(index, asset)| {
                let asset_id = asset.required_string("id")?;
                let asset_class = asset.required_string("class")?;
                let name = asset.required_string("name")?;
                let symbol = asset.required_string("symbol")?;
                let exchange = asset.required_string("exchange")?;
                let status = asset.required_string("status")?;
                let tradable = asset.required_bool("tradable")?;
                SecurityMasterClaim::from_alpaca_asset(
                    asset_id,
                    asset_class,
                    name,
                    symbol,
                    exchange,
                    status,
                    tradable,
                )
                .map_err(|error| {
                    DomainError(format!(
                        "Alpaca asset row {} is invalid: {error}",
                        index + 1
                    ))
                })
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct SecurityMasterRepository<S> {
    store: S,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SecurityMasterCatalogEntry {
    snapshot_id: String,
    provider_id: String,
    received_at_utc: Timestamp,
    relative_path: PathBuf,
    sha256: String,
    byte_length: u64,
    record_count: usize,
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
        // Read the previous catalog before replacing the legacy latest pointer;
        // this migrates a pre-catalog SEC snapshot without losing its history.
        let mut catalog = self.load_catalog_entries()?;
        self.store.replace_index(
            Path::new("runtime/security-master/latest.mrsm-index"),
            &index,
        )?;
        self.store.replace_index(
            &PathBuf::from(format!(
                "runtime/security-master/providers/{}/latest.mrsm-index",
                snapshot.provider_id
            )),
            &index,
        )?;
        catalog.push(SecurityMasterCatalogEntry {
            snapshot_id: snapshot.snapshot_id.clone(),
            provider_id: snapshot.provider_id.clone(),
            received_at_utc: snapshot.received_at_utc.clone(),
            relative_path: object.relative_path.clone(),
            sha256: object.sha256.clone(),
            byte_length: object.byte_length,
            record_count: object.record_count,
        });
        catalog.sort_by(|left, right| {
            (&left.received_at_utc, &left.provider_id, &left.snapshot_id).cmp(&(
                &right.received_at_utc,
                &right.provider_id,
                &right.snapshot_id,
            ))
        });
        catalog.dedup_by(|left, right| left.snapshot_id == right.snapshot_id);
        self.write_catalog(&catalog)?;
        Ok(object)
    }

    pub fn load_history(&self) -> Result<Vec<SecurityMasterSnapshot>, DomainError> {
        let catalog = self.load_catalog_entries()?;
        if catalog.is_empty() {
            return Ok(self.load_active()?.into_iter().collect());
        }
        catalog
            .iter()
            .map(|entry| self.load_catalog_snapshot(entry))
            .collect()
    }

    fn load_catalog_entries(&self) -> Result<Vec<SecurityMasterCatalogEntry>, DomainError> {
        let Some(bytes) = self
            .store
            .get_object(Path::new("runtime/security-master/history.mrsm-index"))?
        else {
            return self
                .load_legacy_catalog_entry()
                .map(|entry| entry.into_iter().collect());
        };
        if !bytes.starts_with(SECURITY_MASTER_CATALOG_MAGIC) {
            return Err(DomainError(
                "security-master history index magic is invalid".to_owned(),
            ));
        }
        let mut cursor = SECURITY_MASTER_CATALOG_MAGIC.len();
        let count_bytes = bytes
            .get(cursor..cursor + 8)
            .ok_or_else(|| DomainError("security-master history index is truncated".to_owned()))?;
        cursor += 8;
        let count =
            usize::try_from(u64::from_be_bytes(count_bytes.try_into().map_err(
                |_| DomainError("security-master history count is invalid".to_owned()),
            )?))
            .map_err(|_| DomainError("security-master history count is too large".to_owned()))?;
        if count > 100_000 {
            return Err(DomainError(
                "security-master history exceeds the reviewed snapshot cap".to_owned(),
            ));
        }
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let fields = decode_fields(take_length_prefixed(&bytes, &mut cursor)?, 7)?;
            entries.push(SecurityMasterCatalogEntry {
                snapshot_id: fields[0].clone(),
                provider_id: fields[1].clone(),
                received_at_utc: Timestamp::parse(&fields[2])?,
                relative_path: PathBuf::from(&fields[3]),
                sha256: fields[4].clone(),
                byte_length: fields[5].parse::<u64>().map_err(|error| {
                    DomainError(format!(
                        "security-master history length is invalid: {error}"
                    ))
                })?,
                record_count: fields[6].parse::<usize>().map_err(|error| {
                    DomainError(format!("security-master history count is invalid: {error}"))
                })?,
            });
        }
        if cursor != bytes.len() {
            return Err(DomainError(
                "security-master history index has trailing bytes".to_owned(),
            ));
        }
        Ok(entries)
    }

    fn load_legacy_catalog_entry(&self) -> Result<Option<SecurityMasterCatalogEntry>, DomainError> {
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
        let relative_path = PathBuf::from(&fields[1]);
        let snapshot_bytes = self
            .store
            .get_object(&relative_path)?
            .ok_or_else(|| DomainError("active security-master snapshot is missing".to_owned()))?;
        let snapshot = SecurityMasterSnapshot::from_record(&snapshot_bytes)?;
        Ok(Some(SecurityMasterCatalogEntry {
            snapshot_id: fields[0].clone(),
            provider_id: snapshot.provider_id,
            received_at_utc: snapshot.received_at_utc,
            relative_path,
            sha256: fields[2].clone(),
            byte_length: fields[3].parse::<u64>().map_err(|error| {
                DomainError(format!("security-master index length is invalid: {error}"))
            })?,
            record_count: fields[4].parse::<usize>().map_err(|error| {
                DomainError(format!("security-master index count is invalid: {error}"))
            })?,
        }))
    }

    fn write_catalog(&self, entries: &[SecurityMasterCatalogEntry]) -> Result<(), DomainError> {
        let mut bytes = SECURITY_MASTER_CATALOG_MAGIC.to_vec();
        bytes.extend_from_slice(&(entries.len() as u64).to_be_bytes());
        for entry in entries {
            let relative_path = entry.relative_path.to_string_lossy();
            let byte_length = entry.byte_length.to_string();
            let record_count = entry.record_count.to_string();
            let record = encode_fields(&[
                &entry.snapshot_id,
                &entry.provider_id,
                entry.received_at_utc.as_str(),
                &relative_path,
                &entry.sha256,
                &byte_length,
                &record_count,
            ]);
            bytes.extend_from_slice(&(record.len() as u64).to_be_bytes());
            bytes.extend_from_slice(&record);
        }
        self.store.replace_index(
            Path::new("runtime/security-master/history.mrsm-index"),
            &bytes,
        )
    }

    fn load_catalog_snapshot(
        &self,
        entry: &SecurityMasterCatalogEntry,
    ) -> Result<SecurityMasterSnapshot, DomainError> {
        let bytes = self
            .store
            .get_object(&entry.relative_path)?
            .ok_or_else(|| DomainError("security-master history snapshot is missing".to_owned()))?;
        if bytes.len() as u64 != entry.byte_length || sha256_hex(&bytes) != entry.sha256 {
            return Err(DomainError(
                "security-master history snapshot failed byte verification".to_owned(),
            ));
        }
        let snapshot = SecurityMasterSnapshot::from_record(&bytes)?;
        if snapshot.snapshot_id != entry.snapshot_id
            || snapshot.provider_id != entry.provider_id
            || snapshot.received_at_utc != entry.received_at_utc
            || snapshot.entries.len() != entry.record_count
        {
            return Err(DomainError(
                "security-master history metadata does not match its snapshot".to_owned(),
            ));
        }
        Ok(snapshot)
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
            "every retained row has provider-required identity fields and a stable claim identity",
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityResolutionPolicy {
    pub version: String,
    pub provider_priority: Vec<String>,
    pub company_name_provider_priority: Vec<String>,
    pub security_type_provider_priority: Vec<String>,
    pub venue_provider_priority: Vec<String>,
    pub symbol_provider_priority: Vec<String>,
    pub status_provider_priority: Vec<String>,
    pub tradable_provider_priority: Vec<String>,
    pub symbol_match: String,
    pub identity_join: String,
    pub knowledge_time_rule: String,
    pub conflict_action: String,
    pub ambiguity_action: String,
    pub unmatched_action: String,
    pub max_candidates: usize,
    pub fingerprint: String,
}

impl IdentityResolutionPolicy {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let mut values = BTreeMap::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "identity-resolution config line {} lacks '='",
                    index + 1
                ))
            })?;
            if !matches!(
                key,
                "identity_resolution_version"
                    | "provider_priority"
                    | "company_name_provider_priority"
                    | "security_type_provider_priority"
                    | "venue_provider_priority"
                    | "symbol_provider_priority"
                    | "status_provider_priority"
                    | "tradable_provider_priority"
                    | "symbol_match"
                    | "identity_join"
                    | "knowledge_time_rule"
                    | "conflict_action"
                    | "ambiguity_action"
                    | "unmatched_action"
                    | "max_candidates"
            ) {
                return Err(DomainError(format!(
                    "unknown identity-resolution config key: {key}"
                )));
            }
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!(
                    "duplicate identity-resolution config key: {key}"
                )));
            }
        }
        let required = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    DomainError(format!("missing identity-resolution config value: {key}"))
                })
        };
        let version = required("identity_resolution_version")?.to_owned();
        if version != "2.0.0" {
            return Err(DomainError(
                "identity_resolution_version must be exactly 2.0.0".to_owned(),
            ));
        }
        let parse_priority = |key: &str| parse_provider_priority(required(key)?, key);
        let provider_priority = parse_priority("provider_priority")?;
        let company_name_provider_priority = parse_priority("company_name_provider_priority")?;
        let security_type_provider_priority = parse_priority("security_type_provider_priority")?;
        let venue_provider_priority = parse_priority("venue_provider_priority")?;
        let symbol_provider_priority = parse_priority("symbol_provider_priority")?;
        let status_provider_priority = parse_priority("status_provider_priority")?;
        let tradable_provider_priority = parse_priority("tradable_provider_priority")?;
        let symbol_match = required("symbol_match")?.to_owned();
        if symbol_match != "exact-case-sensitive" {
            return Err(DomainError(
                "symbol_match must be exact-case-sensitive".to_owned(),
            ));
        }
        let identity_join = required("identity_join")?.to_owned();
        if identity_join != "exact-symbol-and-normalized-venue" {
            return Err(DomainError(
                "identity_join must be exact-symbol-and-normalized-venue".to_owned(),
            ));
        }
        let knowledge_time_rule = required("knowledge_time_rule")?.to_owned();
        if knowledge_time_rule != "snapshot-received-at-or-before-cutoff" {
            return Err(DomainError(
                "knowledge_time_rule must fail closed at the snapshot receipt cutoff".to_owned(),
            ));
        }
        let conflict_action = required("conflict_action")?.to_owned();
        if conflict_action != "retain-all-claims-and-project-by-policy" {
            return Err(DomainError(
                "conflict_action must retain-all-claims-and-project-by-policy".to_owned(),
            ));
        }
        let ambiguity_action = required("ambiguity_action")?.to_owned();
        if ambiguity_action != "retain-provider-subject" {
            return Err(DomainError(
                "ambiguity_action must retain-provider-subject".to_owned(),
            ));
        }
        let unmatched_action = required("unmatched_action")?.to_owned();
        if unmatched_action != "retain-provider-subject" {
            return Err(DomainError(
                "unmatched_action must retain-provider-subject".to_owned(),
            ));
        }
        let max_candidates = required("max_candidates")?
            .parse::<usize>()
            .map_err(|error| DomainError(format!("max_candidates must be an integer: {error}")))?;
        if !(1..=100).contains(&max_candidates) {
            return Err(DomainError(
                "max_candidates must stay between 1 and 100".to_owned(),
            ));
        }
        Ok(Self {
            version,
            provider_priority,
            company_name_provider_priority,
            security_type_provider_priority,
            venue_provider_priority,
            symbol_provider_priority,
            status_provider_priority,
            tradable_provider_priority,
            symbol_match,
            identity_join,
            knowledge_time_rule,
            conflict_action,
            ambiguity_action,
            unmatched_action,
            max_candidates,
            fingerprint: format!("sha256:{}", sha256_hex(text.as_bytes())),
        })
    }
}

fn parse_provider_priority(value: &str, key: &str) -> Result<Vec<String>, DomainError> {
    let providers = value.split('>').map(str::to_owned).collect::<Vec<_>>();
    if providers.is_empty()
        || providers.len() > 8
        || providers.iter().any(|provider| {
            provider.is_empty()
                || provider.len() > 128
                || !provider.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                })
        })
        || providers.iter().collect::<BTreeSet<_>>().len() != providers.len()
    {
        return Err(DomainError(format!(
            "{key} must contain 1-8 unique provider identifiers"
        )));
    }
    Ok(providers)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityResolutionStatus {
    ResolvedProvisional,
    Ambiguous,
    Unresolved,
    NotKnownAtCutoff,
}

impl IdentityResolutionStatus {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::ResolvedProvisional => "resolved-provisional",
            Self::Ambiguous => "ambiguous",
            Self::Unresolved => "unresolved",
            Self::NotKnownAtCutoff => "not-known-at-cutoff",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityCandidate {
    pub claim: SecurityMasterClaim,
    pub provider_id: String,
    pub snapshot_id: String,
    pub known_from_utc: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityFieldEvidence {
    pub provider_id: String,
    pub value: String,
    pub claim_id: String,
    pub receipt_id: String,
    pub snapshot_id: String,
    pub known_from_utc: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityFieldDecision {
    pub field: String,
    pub selected_value: Option<String>,
    pub selected_provider: Option<String>,
    pub agreement: String,
    pub evidence: Vec<IdentityFieldEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityFieldProjection {
    pub fields: Vec<IdentityFieldDecision>,
    pub agreement_count: usize,
    pub conflict_count: usize,
    pub single_source_count: usize,
    pub providers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityResolution {
    pub resolution_id: String,
    pub status: IdentityResolutionStatus,
    pub observed_symbol: String,
    pub provider_subject_id: String,
    pub knowledge_at_utc: Timestamp,
    pub snapshot_id: String,
    pub snapshot_received_at_utc: Timestamp,
    pub provider_id: String,
    pub policy: IdentityResolutionPolicy,
    pub selected: Option<IdentityCandidate>,
    pub candidates: Vec<IdentityCandidate>,
    pub candidate_count: usize,
    pub identity_cluster_count: usize,
    pub snapshots_considered: usize,
    pub field_projection: Option<IdentityFieldProjection>,
}

impl IdentityResolution {
    #[must_use]
    pub fn to_json(&self) -> String {
        let selected = self
            .selected
            .as_ref()
            .map_or_else(|| "null".to_owned(), identity_candidate_json);
        let candidates = self
            .candidates
            .iter()
            .map(identity_candidate_json)
            .collect::<Vec<_>>()
            .join(",");
        let provider_priority = self
            .policy
            .provider_priority
            .iter()
            .map(|provider| format!("\"{}\"", json_escape(provider)))
            .collect::<Vec<_>>()
            .join(",");
        let priority_json = |providers: &[String]| {
            providers
                .iter()
                .map(|provider| format!("\"{}\"", json_escape(provider)))
                .collect::<Vec<_>>()
                .join(",")
        };
        let field_projection = self
            .field_projection
            .as_ref()
            .map_or_else(|| "null".to_owned(), identity_field_projection_json);
        let rationale = match self.status {
            IdentityResolutionStatus::ResolvedProvisional => {
                "All claims known by the cutoff formed one symbol-and-venue identity cluster; each projected field follows the reviewed provider policy."
            }
            IdentityResolutionStatus::Ambiguous => {
                "Known claims formed more than one identity cluster, so policy retained the immutable provider subject instead of guessing."
            }
            IdentityResolutionStatus::Unresolved => {
                "No claim matched the symbol, so policy retained the immutable provider subject."
            }
            IdentityResolutionStatus::NotKnownAtCutoff => {
                "The active snapshot was received after the requested knowledge-time cutoff and cannot be used without look-ahead."
            }
        };
        format!(
            concat!(
                "{{\"schema_version\":\"identity-resolution-v2\",",
                "\"resolution_id\":\"{}\",\"status\":\"{}\",",
                "\"provisional\":true,\"observed_symbol\":\"{}\",",
                "\"provider_subject_id\":\"{}\",\"knowledge_at_utc\":\"{}\",",
                "\"snapshot_id\":\"{}\",\"snapshot_received_at_utc\":\"{}\",",
                "\"provider_id\":\"{}\",\"policy\":{{\"version\":\"{}\",",
                "\"fingerprint\":\"{}\",\"provider_priority\":[{}],",
                "\"company_name_provider_priority\":[{}],",
                "\"security_type_provider_priority\":[{}],",
                "\"venue_provider_priority\":[{}],\"symbol_provider_priority\":[{}],",
                "\"status_provider_priority\":[{}],\"tradable_provider_priority\":[{}],",
                "\"symbol_match\":\"{}\",\"identity_join\":\"{}\",",
                "\"knowledge_time_rule\":\"{}\",\"conflict_action\":\"{}\",",
                "\"ambiguity_action\":\"{}\",\"unmatched_action\":\"{}\",",
                "\"max_candidates\":{}}},",
                "\"selected\":{},\"candidate_count\":{},\"identity_cluster_count\":{},",
                "\"snapshots_considered\":{},\"candidates\":[{}],",
                "\"field_projection\":{},",
                "\"rationale\":\"{}\",\"uncertainties\":[",
                "\"Neither source establishes authoritative issuer-to-security effective dates.\",",
                "\"Known-from time is Market Radar receipt time, not source-effective valid time.\",",
                "\"Selected fields remain policy projections over retained source claims.\"],",
                "\"truth_status\":\"policy-projected-best-available-claim\",",
                "\"observation_subject_rewritten\":false,\"orders_permitted\":false}}"
            ),
            self.resolution_id,
            self.status.token(),
            json_escape(&self.observed_symbol),
            json_escape(&self.provider_subject_id),
            self.knowledge_at_utc,
            self.snapshot_id,
            self.snapshot_received_at_utc,
            json_escape(&self.provider_id),
            self.policy.version,
            self.policy.fingerprint,
            provider_priority,
            priority_json(&self.policy.company_name_provider_priority),
            priority_json(&self.policy.security_type_provider_priority),
            priority_json(&self.policy.venue_provider_priority),
            priority_json(&self.policy.symbol_provider_priority),
            priority_json(&self.policy.status_provider_priority),
            priority_json(&self.policy.tradable_provider_priority),
            self.policy.symbol_match,
            self.policy.identity_join,
            self.policy.knowledge_time_rule,
            self.policy.conflict_action,
            self.policy.ambiguity_action,
            self.policy.unmatched_action,
            self.policy.max_candidates,
            selected,
            self.candidate_count,
            self.identity_cluster_count,
            self.snapshots_considered,
            candidates,
            field_projection,
            json_escape(rationale),
        )
    }
}

impl SecurityMasterSnapshot {
    pub fn resolve_symbol(
        &self,
        symbol: &str,
        knowledge_at_utc: Timestamp,
        policy: &IdentityResolutionPolicy,
    ) -> Result<IdentityResolution, DomainError> {
        resolve_symbol_across_snapshots(
            std::slice::from_ref(self),
            symbol,
            knowledge_at_utc,
            policy,
        )
    }
}

pub fn resolve_symbol_across_snapshots(
    history: &[SecurityMasterSnapshot],
    symbol: &str,
    knowledge_at_utc: Timestamp,
    policy: &IdentityResolutionPolicy,
) -> Result<IdentityResolution, DomainError> {
    validate_symbol(symbol)?;
    for snapshot in history {
        if !policy.provider_priority.contains(&snapshot.provider_id) {
            return Err(DomainError(format!(
                "security-master provider is not reviewed by identity policy: {}",
                snapshot.provider_id
            )));
        }
    }
    let mut latest = BTreeMap::<String, &SecurityMasterSnapshot>::new();
    for snapshot in history
        .iter()
        .filter(|snapshot| snapshot.received_at_utc <= knowledge_at_utc)
    {
        let replace = latest.get(&snapshot.provider_id).is_none_or(|active| {
            (&snapshot.received_at_utc, &snapshot.snapshot_id)
                > (&active.received_at_utc, &active.snapshot_id)
        });
        if replace {
            latest.insert(snapshot.provider_id.clone(), snapshot);
        }
    }
    let earliest_future = history
        .iter()
        .filter(|snapshot| snapshot.received_at_utc > knowledge_at_utc)
        .min_by(|left, right| left.received_at_utc.cmp(&right.received_at_utc));
    let mut candidates = Vec::new();
    for snapshot in latest.values() {
        let first = snapshot
            .entries
            .partition_point(|entry| entry.symbol.as_str() < symbol);
        let after_last = snapshot
            .entries
            .partition_point(|entry| entry.symbol.as_str() <= symbol);
        candidates.extend(snapshot.entries[first..after_last].iter().map(|claim| {
            IdentityCandidate {
                claim: claim.clone(),
                provider_id: snapshot.provider_id.clone(),
                snapshot_id: snapshot.snapshot_id.clone(),
                known_from_utc: snapshot.received_at_utc.clone(),
            }
        }));
    }
    candidates.sort_by(|left, right| {
        (
            provider_rank(&policy.provider_priority, &left.provider_id),
            &left.claim.claim_id,
        )
            .cmp(&(
                provider_rank(&policy.provider_priority, &right.provider_id),
                &right.claim.claim_id,
            ))
    });
    let candidate_count = candidates.len();
    let mut clusters = BTreeMap::<String, Vec<IdentityCandidate>>::new();
    for candidate in &candidates {
        clusters
            .entry(format!(
                "{}|{}",
                candidate.claim.symbol,
                normalize_venue(&candidate.claim.exchange)
            ))
            .or_default()
            .push(candidate.clone());
    }
    let duplicate_provider_ambiguity = clusters.values().any(|cluster| {
        let providers = cluster
            .iter()
            .map(|candidate| candidate.provider_id.as_str())
            .collect::<Vec<_>>();
        providers.iter().collect::<BTreeSet<_>>().len() != providers.len()
    });
    let identity_cluster_count = clusters.len()
        + clusters
            .values()
            .map(|cluster| {
                let unique = cluster
                    .iter()
                    .map(|candidate| candidate.provider_id.as_str())
                    .collect::<BTreeSet<_>>()
                    .len();
                cluster.len().saturating_sub(unique)
            })
            .sum::<usize>();
    let status = if latest.is_empty() && earliest_future.is_some() {
        IdentityResolutionStatus::NotKnownAtCutoff
    } else if candidates.is_empty() {
        IdentityResolutionStatus::Unresolved
    } else if clusters.len() == 1 && !duplicate_provider_ambiguity {
        IdentityResolutionStatus::ResolvedProvisional
    } else {
        IdentityResolutionStatus::Ambiguous
    };
    let selected_cluster = (status == IdentityResolutionStatus::ResolvedProvisional)
        .then(|| clusters.values().next().cloned().unwrap_or_default());
    let selected = selected_cluster.as_ref().and_then(|cluster| {
        cluster
            .iter()
            .min_by_key(|candidate| {
                provider_rank(&policy.provider_priority, &candidate.provider_id)
            })
            .cloned()
    });
    let field_projection = selected_cluster
        .as_ref()
        .map(|cluster| build_identity_field_projection(cluster, policy));
    let selected_snapshots = latest.values().copied().collect::<Vec<_>>();
    let context_snapshot = selected_snapshots
        .iter()
        .copied()
        .max_by(|left, right| left.received_at_utc.cmp(&right.received_at_utc))
        .or(earliest_future);
    let snapshot_received_at_utc = context_snapshot
        .map(|snapshot| snapshot.received_at_utc.clone())
        .unwrap_or_else(|| knowledge_at_utc.clone());
    let snapshot_ids = selected_snapshots
        .iter()
        .map(|snapshot| snapshot.snapshot_id.as_str())
        .collect::<Vec<_>>();
    let snapshot_id = if snapshot_ids.is_empty() {
        context_snapshot.map_or_else(
            || format!("sha256:{}", sha256_hex(b"empty-security-master")),
            |snapshot| snapshot.snapshot_id.clone(),
        )
    } else {
        format!("sha256:{}", sha256_hex(&encode_fields(&snapshot_ids)))
    };
    let provider_subject_id = format!("listing:provider-projection:alpaca:{symbol}");
    let resolution_id = format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            symbol,
            &provider_subject_id,
            knowledge_at_utc.as_str(),
            &snapshot_id,
            &policy.fingerprint,
            status.token(),
        ]))
    );
    Ok(IdentityResolution {
        resolution_id,
        status,
        observed_symbol: symbol.to_owned(),
        provider_subject_id,
        knowledge_at_utc,
        snapshot_id,
        snapshot_received_at_utc,
        provider_id: "market-radar-multi-source-projection".to_owned(),
        policy: policy.clone(),
        selected,
        candidates: candidates.into_iter().take(policy.max_candidates).collect(),
        candidate_count,
        identity_cluster_count,
        snapshots_considered: latest.len(),
        field_projection,
    })
}

fn provider_rank(priority: &[String], provider: &str) -> usize {
    priority
        .iter()
        .position(|candidate| candidate == provider)
        .unwrap_or(priority.len())
}

fn normalize_venue(value: &str) -> String {
    match value.trim().to_ascii_uppercase().as_str() {
        "NASDAQ" => "NASDAQ".to_owned(),
        "NYSE" => "NYSE".to_owned(),
        "NYSE AMERICAN" | "AMEX" => "AMEX".to_owned(),
        "NYSE ARCA" | "NYSEARCA" | "ARCA" => "ARCA".to_owned(),
        "CBOE BZX" | "BATS" => "BATS".to_owned(),
        other => other.to_owned(),
    }
}

fn build_identity_field_projection(
    candidates: &[IdentityCandidate],
    policy: &IdentityResolutionPolicy,
) -> IdentityFieldProjection {
    let fields = vec![
        build_field_decision(
            "company_name",
            candidates,
            &policy.company_name_provider_priority,
            |claim| Some(claim.company_name.clone()),
        ),
        build_field_decision(
            "security_type",
            candidates,
            &policy.security_type_provider_priority,
            |claim| (!claim.asset_class.is_empty()).then(|| claim.asset_class.clone()),
        ),
        build_field_decision(
            "venue",
            candidates,
            &policy.venue_provider_priority,
            |claim| Some(normalize_venue(&claim.exchange)),
        ),
        build_field_decision(
            "symbol",
            candidates,
            &policy.symbol_provider_priority,
            |claim| Some(claim.symbol.clone()),
        ),
        build_field_decision(
            "status",
            candidates,
            &policy.status_provider_priority,
            |claim| (!claim.asset_status.is_empty()).then(|| claim.asset_status.clone()),
        ),
        build_field_decision(
            "tradable",
            candidates,
            &policy.tradable_provider_priority,
            |claim| claim.tradable.map(|value| value.to_string()),
        ),
    ];
    let agreement_count = fields
        .iter()
        .filter(|field| field.agreement == "agreed")
        .count();
    let conflict_count = fields
        .iter()
        .filter(|field| field.agreement == "conflict")
        .count();
    let single_source_count = fields
        .iter()
        .filter(|field| field.agreement == "single-source")
        .count();
    let providers = candidates
        .iter()
        .map(|candidate| candidate.provider_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    IdentityFieldProjection {
        fields,
        agreement_count,
        conflict_count,
        single_source_count,
        providers,
    }
}

fn build_field_decision<F>(
    field: &str,
    candidates: &[IdentityCandidate],
    priority: &[String],
    value_for: F,
) -> IdentityFieldDecision
where
    F: Fn(&SecurityMasterClaim) -> Option<String>,
{
    let mut evidence = candidates
        .iter()
        .filter_map(|candidate| {
            value_for(&candidate.claim).map(|value| IdentityFieldEvidence {
                provider_id: candidate.provider_id.clone(),
                value,
                claim_id: candidate.claim.claim_id.clone(),
                receipt_id: candidate.claim.receipt_id.clone(),
                snapshot_id: candidate.snapshot_id.clone(),
                known_from_utc: candidate.known_from_utc.clone(),
            })
        })
        .collect::<Vec<_>>();
    evidence.sort_by_key(|item| provider_rank(priority, &item.provider_id));
    let selected = evidence.first();
    let normalized = evidence
        .iter()
        .map(|item| normalize_field_value(field, &item.value))
        .collect::<BTreeSet<_>>();
    let agreement = match evidence.len() {
        0 => "unknown",
        1 => "single-source",
        _ if normalized.len() == 1 => "agreed",
        _ => "conflict",
    }
    .to_owned();
    IdentityFieldDecision {
        field: field.to_owned(),
        selected_value: selected.map(|item| item.value.clone()),
        selected_provider: selected.map(|item| item.provider_id.clone()),
        agreement,
        evidence,
    }
}

fn normalize_field_value(field: &str, value: &str) -> String {
    if field == "venue" {
        normalize_venue(value)
    } else {
        value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
    }
}

fn identity_candidate_json(candidate: &IdentityCandidate) -> String {
    let entry = &candidate.claim;
    format!(
        concat!(
            "{{\"claim_id\":\"{}\",\"company_id\":\"{}\",",
            "\"security_id\":\"{}\",\"listing_id\":\"{}\",",
            "\"symbol_assignment_id\":\"{}\",\"company_name\":\"{}\",",
            "\"symbol\":\"{}\",\"venue\":\"{}\",\"cik\":{},",
            "\"asset_id\":{},\"asset_class\":{},\"asset_status\":{},\"tradable\":{},",
            "\"provider_id\":\"{}\",\"snapshot_id\":\"{}\",",
            "\"provider_record_id\":\"{}\",\"source_url\":\"{}\",",
            "\"receipt_id\":\"{}\",\"assignment_known_from_utc\":\"{}\",",
            "\"assignment_known_to_utc\":null,",
            "\"valid_time_basis\":\"first-observed-by-market-radar-not-source-effective-time\"}}"
        ),
        entry.claim_id,
        json_escape(&entry.issuer_id),
        json_escape(&entry.security_id),
        json_escape(&entry.listing_id),
        json_escape(&entry.symbol_assignment_id),
        json_escape(&entry.company_name),
        json_escape(&entry.symbol),
        json_escape(&entry.exchange),
        if entry.cik.is_empty() {
            "null".to_owned()
        } else {
            format!("\"{}\"", entry.cik)
        },
        option_nonempty_string_json(&entry.asset_id),
        option_nonempty_string_json(&entry.asset_class),
        option_nonempty_string_json(&entry.asset_status),
        entry
            .tradable
            .map_or("null".to_owned(), |value| value.to_string()),
        json_escape(&candidate.provider_id),
        candidate.snapshot_id,
        json_escape(&entry.provider_record_id),
        json_escape(&entry.source_url),
        entry.receipt_id,
        candidate.known_from_utc,
    )
}

fn identity_field_projection_json(projection: &IdentityFieldProjection) -> String {
    let fields = projection
        .fields
        .iter()
        .map(|field| {
            let evidence = field
                .evidence
                .iter()
                .map(|item| {
                    format!(
                        concat!(
                            "{{\"provider_id\":\"{}\",\"value\":\"{}\",",
                            "\"claim_id\":\"{}\",\"receipt_id\":\"{}\",",
                            "\"snapshot_id\":\"{}\",\"known_from_utc\":\"{}\"}}"
                        ),
                        json_escape(&item.provider_id),
                        json_escape(&item.value),
                        item.claim_id,
                        item.receipt_id,
                        item.snapshot_id,
                        item.known_from_utc,
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(
                concat!(
                    "{{\"field\":\"{}\",\"selected_value\":{},",
                    "\"selected_provider\":{},\"agreement\":\"{}\",",
                    "\"evidence\":[{}]}}"
                ),
                json_escape(&field.field),
                field.selected_value.as_ref().map_or_else(
                    || "null".to_owned(),
                    |value| format!("\"{}\"", json_escape(value)),
                ),
                field.selected_provider.as_ref().map_or_else(
                    || "null".to_owned(),
                    |value| format!("\"{}\"", json_escape(value)),
                ),
                field.agreement,
                evidence,
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let providers = projection
        .providers
        .iter()
        .map(|provider| format!("\"{}\"", json_escape(provider)))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        concat!(
            "{{\"agreement_count\":{},\"conflict_count\":{},",
            "\"single_source_count\":{},\"providers\":[{}],\"fields\":[{}]}}"
        ),
        projection.agreement_count,
        projection.conflict_count,
        projection.single_source_count,
        providers,
        fields,
    )
}

fn option_nonempty_string_json(value: &str) -> String {
    if value.is_empty() {
        "null".to_owned()
    } else {
        format!("\"{}\"", json_escape(value))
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

impl MarketDataObservation {
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"observation_id\":\"{}\",\"provider_id\":\"{}\",",
                "\"feed\":\"{}\",\"kind\":\"{}\",\"symbol\":\"{}\",",
                "\"provider_timestamp_raw\":\"{}\",",
                "\"provider_timestamp_utc\":\"{}\",\"received_at_utc\":\"{}\",",
                "\"provider_message_id\":\"{}\",\"price_micros\":{},",
                "\"bid_price_micros\":{},\"ask_price_micros\":{},",
                "\"size\":{},\"bid_size\":{},\"ask_size\":{},",
                "\"status_code\":{},\"raw_frame_sha256\":\"{}\",",
                "\"truth_status\":\"external-source-observation\"}}"
            ),
            self.observation_id,
            json_escape(&self.provider_id),
            json_escape(&self.feed),
            self.kind.token(),
            json_escape(&self.symbol),
            json_escape(&self.provider_timestamp_raw),
            self.provider_timestamp_utc,
            self.received_at_utc,
            json_escape(&self.provider_message_id),
            option_i64_json(self.price_micros),
            option_i64_json(self.bid_price_micros),
            option_i64_json(self.ask_price_micros),
            option_u64_json(self.size),
            option_u64_json(self.bid_size),
            option_u64_json(self.ask_size),
            self.status_code.as_ref().map_or_else(
                || "null".to_owned(),
                |value| format!("\"{}\"", json_escape(value))
            ),
            self.raw_frame_sha256,
        )
    }

    fn event_fields(&self) -> Vec<(&'static str, String)> {
        match self.kind {
            MarketDataKind::Trade => vec![
                (
                    "last_price_usd",
                    micros_to_decimal(self.price_micros.unwrap_or_default()),
                ),
                (
                    "trade_size_shares",
                    self.size.unwrap_or_default().to_string(),
                ),
            ],
            MarketDataKind::Quote => vec![
                (
                    "bid_price_usd",
                    micros_to_decimal(self.bid_price_micros.unwrap_or_default()),
                ),
                (
                    "ask_price_usd",
                    micros_to_decimal(self.ask_price_micros.unwrap_or_default()),
                ),
                (
                    "bid_size_round_lots",
                    self.bid_size.unwrap_or_default().to_string(),
                ),
                (
                    "ask_size_round_lots",
                    self.ask_size.unwrap_or_default().to_string(),
                ),
            ],
            MarketDataKind::TradingStatus => vec![(
                "market_status",
                self.status_code
                    .clone()
                    .unwrap_or_else(|| "unknown".to_owned()),
            )],
        }
    }
}

fn option_i64_json(value: Option<i64>) -> String {
    value.map_or_else(|| "null".to_owned(), |number| number.to_string())
}

fn option_u64_json(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), |number| number.to_string())
}

fn micros_to_decimal(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.unsigned_abs();
    format!("{sign}{}.{:06}", absolute / 1_000_000, absolute % 1_000_000)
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
        let trade_message_id = if kind == MarketDataKind::Trade {
            Some(value.required_u64("i")?.to_string())
        } else {
            None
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
        if kind == MarketDataKind::Trade
            && (price_micros.is_some_and(|value| value <= 0) || size == Some(0))
        {
            return Err(DomainError(
                "Alpaca trade price and size must be positive".to_owned(),
            ));
        }
        if kind == MarketDataKind::Quote {
            let bid = bid_price_micros.unwrap_or_default();
            let ask = ask_price_micros.unwrap_or_default();
            if bid <= 0 || ask <= 0 || bid > ask {
                return Err(DomainError(
                    "Alpaca quote must have positive, non-crossed prices".to_owned(),
                ));
            }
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
        let provider_message_id = trade_message_id.unwrap_or_else(|| {
            format!(
                "sha256:{}",
                sha256_hex(&encode_fields(&[
                    &self.feed,
                    kind.token(),
                    symbol,
                    provider_timestamp_raw,
                    &option_i64_json(price_micros),
                    &option_i64_json(bid_price_micros),
                    &option_i64_json(ask_price_micros),
                    &option_u64_json(size),
                    &option_u64_json(bid_size),
                    &option_u64_json(ask_size),
                    status_code.as_deref().unwrap_or(""),
                ]))
            )
        });
        let identity = encode_fields(&[
            "alpaca-market-data",
            &self.feed,
            kind.token(),
            symbol,
            provider_timestamp_raw,
            &provider_message_id,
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

impl AlpacaMarketDataAdapter {
    /// Decode one exact historical-response page after the caller has stored
    /// and receipted its bytes. Alpaca's single-symbol historical schema omits
    /// the live stream's `T` and `S` fields, so they are restored only in the
    /// in-memory parse tree before the shared semantic validator runs.
    pub fn decode_historical_page(
        &self,
        bytes: &[u8],
        kind: &str,
        symbol: &str,
        received_at_utc: &Timestamp,
    ) -> Result<Vec<MarketDataObservation>, DomainError> {
        if bytes.is_empty() || bytes.len() > 4 * 1024 * 1024 {
            return Err(DomainError(
                "historical market-data page is outside reviewed byte bounds".to_owned(),
            ));
        }
        validate_symbol(symbol)?;
        let message_type = match kind {
            "trades" => "t",
            "quotes" => "q",
            _ => {
                return Err(DomainError(
                    "historical market-data kind is unsupported".to_owned(),
                ));
            }
        };
        let root = JsonParser::parse(bytes)?;
        if let Some(response_symbol) = root.optional_string("symbol")?
            && response_symbol != symbol
        {
            return Err(DomainError(
                "historical response symbol does not match the request".to_owned(),
            ));
        }
        let rows = root
            .object_value(kind)?
            .as_array()
            .ok_or_else(|| DomainError(format!("historical {kind} must be an array")))?;
        if rows.len() > 10_000 {
            return Err(DomainError(
                "historical page exceeds the reviewed message cap".to_owned(),
            ));
        }
        let raw_frame_sha256 = format!("sha256:{}", sha256_hex(bytes));
        let mut observations = Vec::with_capacity(rows.len());
        for row in rows {
            let JsonValue::Object(mut object) = row.clone() else {
                return Err(DomainError(
                    "historical market-data row must be an object".to_owned(),
                ));
            };
            object.insert("T".to_owned(), JsonValue::String(message_type.to_owned()));
            object.insert("S".to_owned(), JsonValue::String(symbol.to_owned()));
            if let Some(observation) = self.decode_message(
                &JsonValue::Object(object),
                received_at_utc,
                &raw_frame_sha256,
            )? {
                observations.push(observation);
            }
        }
        Ok(observations)
    }
}

const MAX_LIVE_SYMBOLS: usize = 30;
const MAX_RECENT_OBSERVATIONS: usize = 100;
const MAX_DEDUPE_IDENTITIES: usize = 250_000;
const MAX_TRANSPORT_FRAME_BYTES: usize = 2 * 1024 * 1024;
const MAX_HISTORY_METADATA_BYTES: usize = 4 * 1024;
const MAX_HISTORY_PAGE_BYTES: usize = 4 * 1024 * 1024;
static LIVE_SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveMarketConfig {
    pub feed: String,
    pub symbols: Vec<String>,
    pub timeout_seconds: u32,
    pub max_reconnect_attempts: u32,
    pub gap_backfill_enabled: bool,
    pub gap_backfill_page_limit: u32,
    pub gap_backfill_max_pages: u32,
    pub gap_backfill_max_symbols: u32,
    pub fingerprint: String,
}

impl LiveMarketConfig {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        if text.is_empty() || text.len() > 8_192 {
            return Err(DomainError(
                "live market configuration is outside reviewed byte bounds".to_owned(),
            ));
        }
        let mut values = BTreeMap::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "live market configuration line {} lacks '='",
                    index + 1
                ))
            })?;
            if !matches!(
                key,
                "live_market_version"
                    | "feed"
                    | "symbols"
                    | "timeout_seconds"
                    | "max_reconnect_attempts"
                    | "gap_backfill_enabled"
                    | "gap_backfill_page_limit"
                    | "gap_backfill_max_pages"
                    | "gap_backfill_max_symbols"
            ) {
                return Err(DomainError(format!(
                    "unknown live market configuration key: {key}"
                )));
            }
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!(
                    "duplicate live market configuration key: {key}"
                )));
            }
        }
        let required = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| DomainError(format!("missing live market value: {key}")))
        };
        if required("live_market_version")? != "1.0.0" {
            return Err(DomainError(
                "live_market_version must be exactly 1.0.0".to_owned(),
            ));
        }
        let feed = required("feed")?.to_owned();
        if !matches!(feed.as_str(), "iex" | "sip" | "delayed_sip" | "test") {
            return Err(DomainError(
                "live market feed must be iex, sip, delayed_sip, or test".to_owned(),
            ));
        }
        let symbols = required("symbols")?
            .split(',')
            .map(str::trim)
            .map(str::to_ascii_uppercase)
            .collect::<Vec<_>>();
        if symbols.is_empty()
            || symbols.len() > MAX_LIVE_SYMBOLS
            || symbols.iter().any(|symbol| !valid_live_symbol(symbol))
            || symbols.iter().collect::<BTreeSet<_>>().len() != symbols.len()
        {
            return Err(DomainError(
                "live market symbols must be 1-30 unique ticker symbols".to_owned(),
            ));
        }
        if feed == "test" && symbols != ["FAKEPACA"] {
            return Err(DomainError(
                "the Alpaca test feed requires the single symbol FAKEPACA".to_owned(),
            ));
        }
        let timeout_seconds =
            parse_bounded_u32(required("timeout_seconds")?, "timeout_seconds", 5, 60)?;
        let max_reconnect_attempts = parse_bounded_u32(
            required("max_reconnect_attempts")?,
            "max_reconnect_attempts",
            1,
            20,
        )?;
        let gap_backfill_enabled = match values.get("gap_backfill_enabled").map(String::as_str) {
            None | Some("true") => true,
            Some("false") => false,
            Some(_) => {
                return Err(DomainError(
                    "gap_backfill_enabled must be true or false".to_owned(),
                ));
            }
        };
        let gap_backfill_page_limit = values
            .get("gap_backfill_page_limit")
            .map_or(Ok(1_000), |value| {
                parse_bounded_u32(value, "gap_backfill_page_limit", 1, 10_000)
            })?;
        let gap_backfill_max_pages = values
            .get("gap_backfill_max_pages")
            .map_or(Ok(4), |value| {
                parse_bounded_u32(value, "gap_backfill_max_pages", 1, 20)
            })?;
        let gap_backfill_max_symbols = values
            .get("gap_backfill_max_symbols")
            .map_or(Ok(5), |value| {
                parse_bounded_u32(value, "gap_backfill_max_symbols", 1, 5)
            })?;
        let canonical = format!(
            concat!(
                "live_market_version=1.0.0\nfeed={}\nsymbols={}\n",
                "timeout_seconds={}\nmax_reconnect_attempts={}\n",
                "gap_backfill_enabled={}\ngap_backfill_page_limit={}\n",
                "gap_backfill_max_pages={}\ngap_backfill_max_symbols={}\n"
            ),
            feed,
            symbols.join(","),
            timeout_seconds,
            max_reconnect_attempts,
            gap_backfill_enabled,
            gap_backfill_page_limit,
            gap_backfill_max_pages,
            gap_backfill_max_symbols,
        );
        Ok(Self {
            feed,
            symbols,
            timeout_seconds,
            max_reconnect_attempts,
            gap_backfill_enabled,
            gap_backfill_page_limit,
            gap_backfill_max_pages,
            gap_backfill_max_symbols,
            fingerprint: format!("sha256:{}", sha256_hex(canonical.as_bytes())),
        })
    }

    fn to_json(&self) -> String {
        let symbols = self
            .symbols
            .iter()
            .map(|symbol| format!("\"{}\"", json_escape(symbol)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"schema_version\":\"live-market-config-v1\",",
                "\"feed\":\"{}\",\"symbols\":[{}],\"timeout_seconds\":{},",
                "\"max_reconnect_attempts\":{},\"gap_backfill_enabled\":{},",
                "\"gap_backfill_page_limit\":{},\"gap_backfill_max_pages\":{},",
                "\"gap_backfill_max_symbols\":{},\"fingerprint\":\"{}\",",
                "\"orders_permitted\":false}}\n"
            ),
            self.feed,
            symbols,
            self.timeout_seconds,
            self.max_reconnect_attempts,
            self.gap_backfill_enabled,
            self.gap_backfill_page_limit,
            self.gap_backfill_max_pages,
            self.gap_backfill_max_symbols,
            self.fingerprint
        )
    }
}

const REVIEWED_CALENDAR_SOURCE: &str = "https://www.nyse.com/trade/hours-calendars";

/// Strict, secret-free policy for the always-on observation recorder. The
/// checked-in exchange calendar is deliberately coverage-bounded: outside the
/// reviewed date range the scheduler fails closed instead of guessing whether
/// a market session exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketSessionRecorderConfig {
    pub enabled: bool,
    pub feed: String,
    pub symbols: Vec<String>,
    pub timezone: String,
    pub regular_open_local: String,
    pub regular_close_local: String,
    pub calendar_valid_from: String,
    pub calendar_valid_through: String,
    pub holidays: BTreeSet<String>,
    pub early_closes: BTreeMap<String, String>,
    pub poll_seconds: u32,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketSessionWindow {
    pub session_date: String,
    pub opens_at_utc: Timestamp,
    pub closes_at_utc: Timestamp,
    pub early_close: bool,
}

impl MarketSessionWindow {
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"session_date\":\"{}\",\"opens_at_utc\":\"{}\",",
                "\"closes_at_utc\":\"{}\",\"early_close\":{}}}"
            ),
            self.session_date, self.opens_at_utc, self.closes_at_utc, self.early_close
        )
    }
}

impl MarketSessionRecorderConfig {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        if text.is_empty() || text.len() > 32_768 {
            return Err(DomainError(
                "market recorder configuration is outside reviewed byte bounds".to_owned(),
            ));
        }
        let mut values = BTreeMap::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "market recorder configuration line {} lacks '='",
                    index + 1
                ))
            })?;
            if !matches!(
                key,
                "market_recorder_version"
                    | "enabled"
                    | "feed"
                    | "symbols"
                    | "timezone"
                    | "regular_open_local"
                    | "regular_close_local"
                    | "calendar_source_url"
                    | "calendar_valid_from"
                    | "calendar_valid_through"
                    | "holidays"
                    | "early_closes"
                    | "poll_seconds"
            ) {
                return Err(DomainError(format!(
                    "unknown market recorder configuration key: {key}"
                )));
            }
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!(
                    "duplicate market recorder configuration key: {key}"
                )));
            }
        }
        let required = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| DomainError(format!("missing market recorder value: {key}")))
        };
        if required("market_recorder_version")? != "1.0.0" {
            return Err(DomainError(
                "market_recorder_version must be exactly 1.0.0".to_owned(),
            ));
        }
        let enabled = parse_strict_bool(required("enabled")?, "enabled")?;
        let feed = required("feed")?.to_owned();
        if !matches!(feed.as_str(), "iex" | "sip" | "delayed_sip") {
            return Err(DomainError(
                "market recorder feed must be iex, sip, or delayed_sip".to_owned(),
            ));
        }
        let symbols = required("symbols")?
            .split(',')
            .map(str::trim)
            .map(str::to_ascii_uppercase)
            .collect::<Vec<_>>();
        if symbols.is_empty()
            || symbols.len() > MAX_LIVE_SYMBOLS
            || symbols.iter().any(|symbol| !valid_live_symbol(symbol))
            || symbols.iter().collect::<BTreeSet<_>>().len() != symbols.len()
        {
            return Err(DomainError(
                "market recorder symbols must be 1-30 unique ticker symbols".to_owned(),
            ));
        }
        let timezone = required("timezone")?.to_owned();
        if timezone != "America/New_York" {
            return Err(DomainError(
                "market recorder timezone must be America/New_York".to_owned(),
            ));
        }
        if required("calendar_source_url")? != REVIEWED_CALENDAR_SOURCE {
            return Err(DomainError(
                "market recorder calendar source is not the reviewed NYSE source".to_owned(),
            ));
        }
        let regular_open_local = parse_local_time(required("regular_open_local")?)?;
        let regular_close_local = parse_local_time(required("regular_close_local")?)?;
        if local_seconds(&regular_open_local)? >= local_seconds(&regular_close_local)? {
            return Err(DomainError(
                "market recorder regular open must precede close".to_owned(),
            ));
        }
        let calendar_valid_from = parse_date(required("calendar_valid_from")?)?;
        let calendar_valid_through = parse_date(required("calendar_valid_through")?)?;
        if calendar_valid_from > calendar_valid_through {
            return Err(DomainError(
                "market recorder calendar coverage is reversed".to_owned(),
            ));
        }
        let holidays = parse_date_set(values.get("holidays").map_or("", String::as_str))?;
        let mut early_closes = BTreeMap::new();
        for entry in split_optional_csv(values.get("early_closes").map_or("", String::as_str)) {
            let (date, local_time) = entry.split_once('@').ok_or_else(|| {
                DomainError("early close entries must use YYYY-MM-DD@HH:MM:SS".to_owned())
            })?;
            let date = parse_date(date)?;
            let local_time = parse_local_time(local_time)?;
            if local_seconds(&local_time)? <= local_seconds(&regular_open_local)?
                || local_seconds(&local_time)? > local_seconds(&regular_close_local)?
            {
                return Err(DomainError(
                    "early close must fall after open and no later than regular close".to_owned(),
                ));
            }
            if early_closes.insert(date, local_time).is_some() {
                return Err(DomainError("duplicate early close date".to_owned()));
            }
        }
        if holidays
            .iter()
            .chain(early_closes.keys())
            .any(|date| date < &calendar_valid_from || date > &calendar_valid_through)
        {
            return Err(DomainError(
                "market recorder calendar exception falls outside coverage".to_owned(),
            ));
        }
        if holidays.iter().any(|date| early_closes.contains_key(date)) {
            return Err(DomainError(
                "a market date cannot be both a holiday and an early close".to_owned(),
            ));
        }
        let poll_seconds = parse_bounded_u32(required("poll_seconds")?, "poll_seconds", 1, 60)?;
        let mut config = Self {
            enabled,
            feed,
            symbols,
            timezone,
            regular_open_local,
            regular_close_local,
            calendar_valid_from,
            calendar_valid_through,
            holidays,
            early_closes,
            poll_seconds,
            fingerprint: String::new(),
        };
        config.fingerprint = format!("sha256:{}", sha256_hex(config.canonical_text().as_bytes()));
        Ok(config)
    }

    #[must_use]
    pub fn canonical_text(&self) -> String {
        format!(
            concat!(
                "market_recorder_version=1.0.0\nenabled={}\nfeed={}\nsymbols={}\n",
                "timezone=America/New_York\nregular_open_local={}\nregular_close_local={}\n",
                "calendar_source_url={}\ncalendar_valid_from={}\ncalendar_valid_through={}\n",
                "holidays={}\nearly_closes={}\npoll_seconds={}\n"
            ),
            self.enabled,
            self.feed,
            self.symbols.join(","),
            self.regular_open_local,
            self.regular_close_local,
            REVIEWED_CALENDAR_SOURCE,
            self.calendar_valid_from,
            self.calendar_valid_through,
            self.holidays.iter().cloned().collect::<Vec<_>>().join(","),
            self.early_closes
                .iter()
                .map(|(date, time)| format!("{date}@{time}"))
                .collect::<Vec<_>>()
                .join(","),
            self.poll_seconds,
        )
    }

    pub fn live_market_config(&self) -> Result<LiveMarketConfig, DomainError> {
        LiveMarketConfig::parse(&format!(
            concat!(
                "live_market_version=1.0.0\nfeed={}\nsymbols={}\n",
                "timeout_seconds=15\nmax_reconnect_attempts=5\n",
                "gap_backfill_enabled=true\ngap_backfill_page_limit=1000\n",
                "gap_backfill_max_pages=4\ngap_backfill_max_symbols=5\n"
            ),
            self.feed,
            self.symbols.join(",")
        ))
    }

    pub fn window_for_date(&self, date: &str) -> Result<Option<MarketSessionWindow>, DomainError> {
        let date = parse_date(date)?;
        if date < self.calendar_valid_from || date > self.calendar_valid_through {
            return Err(DomainError(format!(
                "market calendar has no reviewed coverage for {date}"
            )));
        }
        let day_number = utc_date_day_number(&date)?;
        let weekday = (day_number + 3).rem_euclid(7);
        if weekday >= 5 || self.holidays.contains(&date) {
            return Ok(None);
        }
        let close = self
            .early_closes
            .get(&date)
            .unwrap_or(&self.regular_close_local);
        let offset_hours = if new_york_daylight_time(&date)? { 4 } else { 5 };
        Ok(Some(MarketSessionWindow {
            session_date: date.clone(),
            opens_at_utc: local_market_time_to_utc(&date, &self.regular_open_local, offset_hours)?,
            closes_at_utc: local_market_time_to_utc(&date, close, offset_hours)?,
            early_close: self.early_closes.contains_key(&date),
        }))
    }
}

fn parse_strict_bool(value: &str, key: &str) -> Result<bool, DomainError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(DomainError(format!("{key} must be true or false"))),
    }
}

fn split_optional_csv(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
}

fn parse_date_set(value: &str) -> Result<BTreeSet<String>, DomainError> {
    split_optional_csv(value).map(parse_date).collect()
}

fn parse_date(value: &str) -> Result<String, DomainError> {
    utc_date_day_number(value)?;
    Ok(value.to_owned())
}

fn parse_local_time(value: &str) -> Result<String, DomainError> {
    local_seconds(value)?;
    Ok(value.to_owned())
}

fn local_seconds(value: &str) -> Result<u32, DomainError> {
    if !value.is_ascii()
        || value.len() != 8
        || value.as_bytes()[2] != b':'
        || value.as_bytes()[5] != b':'
    {
        return Err(DomainError(format!("invalid local market time: {value}")));
    }
    let hour = value[0..2]
        .parse::<u32>()
        .map_err(|_| DomainError(format!("invalid local market time: {value}")))?;
    let minute = value[3..5]
        .parse::<u32>()
        .map_err(|_| DomainError(format!("invalid local market time: {value}")))?;
    let second = value[6..8]
        .parse::<u32>()
        .map_err(|_| DomainError(format!("invalid local market time: {value}")))?;
    if hour > 23 || minute > 59 || second > 59 {
        return Err(DomainError(format!("invalid local market time: {value}")));
    }
    Ok(hour * 3_600 + minute * 60 + second)
}

fn new_york_daylight_time(date: &str) -> Result<bool, DomainError> {
    let year = date[0..4]
        .parse::<i64>()
        .map_err(|_| DomainError(format!("invalid market date: {date}")))?;
    let month = date[5..7]
        .parse::<u32>()
        .map_err(|_| DomainError(format!("invalid market date: {date}")))?;
    let day = date[8..10]
        .parse::<u32>()
        .map_err(|_| DomainError(format!("invalid market date: {date}")))?;
    let sunday = |month: u32, occurrence: u32| -> Result<u32, DomainError> {
        let first = format!("{year:04}-{month:02}-01");
        let weekday = (utc_date_day_number(&first)? + 3).rem_euclid(7) as u32;
        let first_sunday = 1 + (6 + 7 - weekday) % 7;
        Ok(first_sunday + 7 * (occurrence - 1))
    };
    let second_sunday_march = sunday(3, 2)?;
    let first_sunday_november = sunday(11, 1)?;
    Ok(month > 3 && month < 11
        || (month == 3 && day >= second_sunday_march)
        || (month == 11 && day < first_sunday_november))
}

fn local_market_time_to_utc(
    date: &str,
    local_time: &str,
    offset_hours: u32,
) -> Result<Timestamp, DomainError> {
    let seconds = local_seconds(local_time)? + offset_hours * 3_600;
    if seconds >= 86_400 {
        return Err(DomainError(
            "market session time crosses the reviewed UTC date boundary".to_owned(),
        ));
    }
    Timestamp::parse(&format!(
        "{date}T{:02}:{:02}:{:02}Z",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    ))
}

fn valid_live_symbol(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 15
        && value.bytes().all(|byte| {
            byte.is_ascii_uppercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
}

#[derive(Debug, Clone)]
pub struct MarketFrameOutcome {
    pub receipt_id: String,
    pub quality_report_id: String,
    pub observations: Vec<MarketDataObservation>,
    pub canonical_event_count: usize,
    pub quarantined: bool,
}

#[derive(Debug, Clone)]
pub struct MarketDataIngestion {
    archive: LocalArchive,
    adapter: AlpacaMarketDataAdapter,
    fingerprints: Fingerprints,
}

impl MarketDataIngestion {
    #[must_use]
    pub fn new(
        archive: LocalArchive,
        adapter: AlpacaMarketDataAdapter,
        fingerprints: Fingerprints,
    ) -> Self {
        Self {
            archive,
            adapter,
            fingerprints,
        }
    }

    pub fn ingest_frame(
        &self,
        bytes: &[u8],
        received_at_utc: Timestamp,
        connection_id: &str,
        source_cursor: u64,
    ) -> Result<MarketFrameOutcome, DomainError> {
        let descriptor = self.adapter.descriptor();
        let raw = self.archive.store_raw_with_media_type(
            &received_at_utc,
            &descriptor.provider_id,
            "json",
            "application/vnd.alpaca.market-data-frame+json",
            bytes,
        )?;
        let request_id = format!("{connection_id}-{source_cursor}");
        let receipt_id = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                &request_id,
                received_at_utc.as_str(),
                &raw.sha256,
                &raw.byte_length.to_string(),
            ]))
        );
        let receipt = Receipt {
            receipt_id: receipt_id.clone(),
            request_id,
            connector_id: "alpaca-stock-websocket-v1".to_owned(),
            source_id: descriptor.provider_id.clone(),
            source_url: descriptor.source_url.clone(),
            received_at_utc: received_at_utc.clone(),
            raw_sha256: raw.sha256.clone(),
            raw_uri: raw.uri(),
            byte_length: raw.byte_length,
            fictional: false,
        };
        self.archive.write_receipt(&receipt)?;
        let observations = match self.adapter.decode_frame(bytes, &received_at_utc) {
            Ok(observations) => observations,
            Err(_) => {
                let report = QualityReport::new(
                    receipt_id.clone(),
                    vec![QualityCheck {
                        control_id: "MR-MARKET-FRAME-001".to_owned(),
                        status: CheckStatus::Fail,
                        message: "Provider frame failed bounded syntax or semantic validation"
                            .to_owned(),
                    }],
                );
                self.archive.write_quality_report(
                    &received_at_utc,
                    &descriptor.provider_id,
                    &report,
                )?;
                self.archive.write_quarantine_marker(
                    &received_at_utc,
                    &descriptor.provider_id,
                    &receipt_id,
                    &report.report_id,
                )?;
                return Ok(MarketFrameOutcome {
                    receipt_id,
                    quality_report_id: report.report_id,
                    observations: Vec::new(),
                    canonical_event_count: 0,
                    quarantined: true,
                });
            }
        };
        let report = QualityReport::new(
            receipt_id.clone(),
            vec![
                QualityCheck {
                    control_id: "MR-MARKET-FRAME-001".to_owned(),
                    status: CheckStatus::Pass,
                    message: "Provider frame passed bounded JSON validation".to_owned(),
                },
                QualityCheck {
                    control_id: "MR-MARKET-SEM-001".to_owned(),
                    status: CheckStatus::Pass,
                    message: "Recognized observations passed price, size, symbol, and time checks"
                        .to_owned(),
                },
            ],
        );
        self.archive
            .write_quality_report(&received_at_utc, &descriptor.provider_id, &report)?;
        let canonical_event_count = self.persist_observations(
            &descriptor,
            &raw,
            &receipt_id,
            &received_at_utc,
            &observations,
            "alpaca-stock-websocket-v1",
        )?;
        Ok(MarketFrameOutcome {
            receipt_id,
            quality_report_id: report.report_id,
            observations,
            canonical_event_count,
            quarantined: false,
        })
    }

    fn persist_observations(
        &self,
        descriptor: &AdapterDescriptor,
        raw: &StoredObject,
        receipt_id: &str,
        received_at_utc: &Timestamp,
        observations: &[MarketDataObservation],
        connector_id: &str,
    ) -> Result<usize, DomainError> {
        let mut canonical_event_count = 0_usize;
        for observation in observations {
            for (field_index, (measure, value)) in
                observation.event_fields().into_iter().enumerate()
            {
                let source_sequence = observation_source_sequence(observation)?
                    .checked_mul(8)
                    .and_then(|value| value.checked_add(field_index as u64))
                    .ok_or_else(|| DomainError("market source cursor overflowed".to_owned()))?;
                let mut fingerprints = self.fingerprints.clone();
                fingerprints
                    .insert_sha256("raw_market_frame", observation.raw_frame_sha256.clone());
                fingerprints.insert_sha256(
                    "market_adapter_contract",
                    sha256_hex(descriptor.contract_version.as_bytes()),
                );
                let subject_id =
                    format!("listing:provider-projection:alpaca:{}", observation.symbol);
                let event = CanonicalEvent::from_draft(
                    EventDraft {
                        kind: ObservationKind::Trade,
                        subject_id: subject_id.clone(),
                        occurred_at_utc: Some(observation.provider_timestamp_utc.clone()),
                        published_at_utc: None,
                        source_sequence,
                        source_url: descriptor.source_url.clone(),
                        measure: measure.to_owned(),
                        value,
                    },
                    format!("sha256:{}", raw.sha256),
                    receipt_id.to_owned(),
                    received_at_utc.clone(),
                    fingerprints.clone(),
                );
                self.archive.write_intake_event(
                    received_at_utc,
                    &descriptor.provider_id,
                    receipt_id,
                    &event,
                )?;
                let committed_at_utc = Timestamp::now_utc()?;
                let envelope = ChangeEnvelope::new_external(
                    ChangeOperation::Create,
                    connector_id.to_owned(),
                    descriptor.provider_id.clone(),
                    source_sequence,
                    subject_id,
                    measure.to_owned(),
                    None,
                    event.event_id,
                    Some(observation.provider_timestamp_utc.clone()),
                    received_at_utc.clone(),
                    committed_at_utc,
                    receipt_id.to_owned(),
                    raw.sha256.clone(),
                    fingerprints,
                );
                self.archive.write_change_envelope(&envelope, true, false)?;
                canonical_event_count += 1;
            }
        }
        Ok(canonical_event_count)
    }
}

fn observation_source_sequence(observation: &MarketDataObservation) -> Result<u64, DomainError> {
    let digest = observation
        .observation_id
        .strip_prefix("sha256:")
        .ok_or_else(|| DomainError("market observation identity is invalid".to_owned()))?;
    let prefix = digest
        .get(..15)
        .ok_or_else(|| DomainError("market observation identity is truncated".to_owned()))?;
    u64::from_str_radix(prefix, 16)
        .map_err(|_| DomainError("market observation identity is invalid".to_owned()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoricalPageMetadata {
    pub status_code: u16,
    pub kind: String,
    pub symbol: String,
    pub page: u32,
    pub has_more: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct HistoricalPageOutcome {
    pub receipt_id: String,
    pub status_code: u16,
    pub observation_count: usize,
    pub canonical_event_count: usize,
    pub truncated: bool,
}

impl MarketDataIngestion {
    pub fn ingest_historical_page(
        &self,
        gap_id: &str,
        metadata: &HistoricalPageMetadata,
        bytes: &[u8],
        received_at_utc: Timestamp,
    ) -> Result<HistoricalPageOutcome, DomainError> {
        validate_symbol(&metadata.symbol)?;
        if !matches!(metadata.kind.as_str(), "trades" | "quotes")
            || metadata.page == 0
            || bytes.len() > 4 * 1024 * 1024
        {
            return Err(DomainError(
                "historical page metadata violates reviewed bounds".to_owned(),
            ));
        }
        let source_url = format!(
            "https://data.alpaca.markets/v2/stocks/{}/{}",
            metadata.symbol, metadata.kind
        );
        let raw = self.archive.store_raw_with_media_type(
            &received_at_utc,
            "alpaca-market-data-backfill",
            "json",
            "application/json",
            bytes,
        )?;
        let request_id = format!(
            "{}-{}-{}-{}",
            gap_id.trim_start_matches("sha256:"),
            metadata.symbol,
            metadata.kind,
            metadata.page
        );
        let receipt_id = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                &request_id,
                received_at_utc.as_str(),
                &raw.sha256,
                &raw.byte_length.to_string(),
            ]))
        );
        let receipt = Receipt {
            receipt_id: receipt_id.clone(),
            request_id,
            connector_id: "alpaca-historical-gap-recovery-v1".to_owned(),
            source_id: "alpaca-market-data".to_owned(),
            source_url: source_url.clone(),
            received_at_utc: received_at_utc.clone(),
            raw_sha256: raw.sha256.clone(),
            raw_uri: raw.uri(),
            byte_length: raw.byte_length,
            fictional: false,
        };
        self.archive.write_receipt(&receipt)?;
        if metadata.status_code != 200 {
            let report = QualityReport::new(
                receipt_id.clone(),
                vec![QualityCheck {
                    control_id: "MR-MARKET-BACKFILL-HTTP-001".to_owned(),
                    status: CheckStatus::Fail,
                    message: format!(
                        "Historical provider returned reviewed status {}",
                        metadata.status_code
                    ),
                }],
            );
            self.archive.write_quality_report(
                &received_at_utc,
                "alpaca-market-data-backfill",
                &report,
            )?;
            return Ok(HistoricalPageOutcome {
                receipt_id,
                status_code: metadata.status_code,
                observation_count: 0,
                canonical_event_count: 0,
                truncated: false,
            });
        }
        let observations = match self.adapter.decode_historical_page(
            bytes,
            &metadata.kind,
            &metadata.symbol,
            &received_at_utc,
        ) {
            Ok(value) => value,
            Err(error) => {
                let report = QualityReport::new(
                    receipt_id.clone(),
                    vec![QualityCheck {
                        control_id: "MR-MARKET-BACKFILL-PAGE-001".to_owned(),
                        status: CheckStatus::Fail,
                        message: "Historical page failed bounded syntax or semantic validation"
                            .to_owned(),
                    }],
                );
                self.archive.write_quality_report(
                    &received_at_utc,
                    "alpaca-market-data-backfill",
                    &report,
                )?;
                self.archive.write_quarantine_marker(
                    &received_at_utc,
                    "alpaca-market-data-backfill",
                    &receipt_id,
                    &report.report_id,
                )?;
                return Err(error);
            }
        };
        let report = QualityReport::new(
            receipt_id.clone(),
            vec![
                QualityCheck {
                    control_id: "MR-MARKET-BACKFILL-PAGE-001".to_owned(),
                    status: CheckStatus::Pass,
                    message: "Historical page passed bounded JSON validation".to_owned(),
                },
                QualityCheck {
                    control_id: "MR-MARKET-SEM-001".to_owned(),
                    status: CheckStatus::Pass,
                    message: "Recovered observations passed market semantic checks".to_owned(),
                },
            ],
        );
        self.archive.write_quality_report(
            &received_at_utc,
            "alpaca-market-data-backfill",
            &report,
        )?;
        let descriptor = AdapterDescriptor {
            provider_id: "alpaca-market-data".to_owned(),
            source_url,
            contract_version: "stocks-historical-v2-2026-12".to_owned(),
            capabilities: [metadata.kind.clone()].into_iter().collect(),
        };
        let canonical_event_count = self.persist_observations(
            &descriptor,
            &raw,
            &receipt_id,
            &received_at_utc,
            &observations,
            "alpaca-historical-gap-recovery-v1",
        )?;
        Ok(HistoricalPageOutcome {
            receipt_id,
            status_code: 200,
            observation_count: observations.len(),
            canonical_event_count,
            truncated: metadata.truncated,
        })
    }
}

#[derive(Debug, Clone)]
struct LiveMarketHealth {
    state: &'static str,
    config: Option<LiveMarketConfig>,
    started_at_utc: Option<Timestamp>,
    connection_attempts: u64,
    reconnects: u64,
    gap_markers: u64,
    gap_backfill_attempts: u64,
    gap_backfill_succeeded: u64,
    gap_backfill_failed: u64,
    gap_backfill_pages: u64,
    gap_backfill_observations: u64,
    gap_backfill_events: u64,
    replay_publications: u64,
    sealed_replay_events: u64,
    frames_received: u64,
    observations_received: u64,
    semantic_duplicates: u64,
    canonical_events_written: u64,
    quarantined_frames: u64,
    dedupe_window_resets: u64,
    last_receipt_id: Option<String>,
    last_provider_at_utc: Option<Timestamp>,
    last_received_at_utc: Option<Timestamp>,
    last_gap_id: Option<String>,
    last_gap_status: Option<String>,
    last_gap_reconciled_at_utc: Option<Timestamp>,
    last_replay_fingerprint: Option<String>,
    last_replay_published_at_utc: Option<Timestamp>,
    last_error: Option<String>,
    recent: VecDeque<MarketDataObservation>,
    seen_observation_ids: BTreeSet<String>,
}

impl Default for LiveMarketHealth {
    fn default() -> Self {
        Self {
            state: "idle",
            config: None,
            started_at_utc: None,
            connection_attempts: 0,
            reconnects: 0,
            gap_markers: 0,
            gap_backfill_attempts: 0,
            gap_backfill_succeeded: 0,
            gap_backfill_failed: 0,
            gap_backfill_pages: 0,
            gap_backfill_observations: 0,
            gap_backfill_events: 0,
            replay_publications: 0,
            sealed_replay_events: 0,
            frames_received: 0,
            observations_received: 0,
            semantic_duplicates: 0,
            canonical_events_written: 0,
            quarantined_frames: 0,
            dedupe_window_resets: 0,
            last_receipt_id: None,
            last_provider_at_utc: None,
            last_received_at_utc: None,
            last_gap_id: None,
            last_gap_status: None,
            last_gap_reconciled_at_utc: None,
            last_replay_fingerprint: None,
            last_replay_published_at_utc: None,
            last_error: None,
            recent: VecDeque::new(),
            seen_observation_ids: BTreeSet::new(),
        }
    }
}

impl LiveMarketHealth {
    fn reset(&mut self, config: LiveMarketConfig, started_at_utc: Timestamp) {
        *self = Self {
            state: "connecting",
            config: Some(config),
            started_at_utc: Some(started_at_utc),
            ..Self::default()
        };
    }

    fn record_outcome(&mut self, outcome: MarketFrameOutcome, received_at_utc: Timestamp) {
        self.frames_received = self.frames_received.saturating_add(1);
        self.last_receipt_id = Some(outcome.receipt_id);
        self.last_received_at_utc = Some(received_at_utc);
        if outcome.quarantined {
            self.quarantined_frames = self.quarantined_frames.saturating_add(1);
            return;
        }
        self.canonical_events_written = self
            .canonical_events_written
            .saturating_add(outcome.canonical_event_count as u64);
        for observation in outcome.observations {
            if self.seen_observation_ids.len() >= MAX_DEDUPE_IDENTITIES {
                self.seen_observation_ids.clear();
                self.dedupe_window_resets = self.dedupe_window_resets.saturating_add(1);
            }
            if !self
                .seen_observation_ids
                .insert(observation.observation_id.clone())
            {
                self.semantic_duplicates = self.semantic_duplicates.saturating_add(1);
                continue;
            }
            self.observations_received = self.observations_received.saturating_add(1);
            self.last_provider_at_utc = Some(observation.provider_timestamp_utc.clone());
            self.recent.push_front(observation);
            self.recent.truncate(MAX_RECENT_OBSERVATIONS);
        }
    }

    fn to_json(&self, running: bool, credentials_configured: bool) -> String {
        let recent = self
            .recent
            .iter()
            .map(MarketDataObservation::to_json)
            .collect::<Vec<_>>()
            .join(",");
        let (feed, symbols, config_fingerprint, gap_backfill_config) =
            self.config.as_ref().map_or_else(
                || {
                    (
                        "null".to_owned(),
                        "[]".to_owned(),
                        "null".to_owned(),
                        "null".to_owned(),
                    )
                },
                |config| {
                    (
                        format!("\"{}\"", json_escape(&config.feed)),
                        format!(
                            "[{}]",
                            config
                                .symbols
                                .iter()
                                .map(|symbol| format!("\"{}\"", json_escape(symbol)))
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                        format!("\"{}\"", config.fingerprint),
                        format!(
                            concat!(
                                "{{\"enabled\":{},\"page_limit\":{},",
                                "\"max_pages_per_kind\":{},\"max_symbols\":{}}}"
                            ),
                            config.gap_backfill_enabled,
                            config.gap_backfill_page_limit,
                            config.gap_backfill_max_pages,
                            config.gap_backfill_max_symbols,
                        ),
                    )
                },
            );
        format!(
            concat!(
                "{{\"provider_id\":\"alpaca-market-data\",\"state\":\"{}\",",
                "\"running\":{},\"credentials_configured\":{},",
                "\"credential_store\":\"macos-keychain\",\"feed\":{},",
                "\"symbols\":{},\"configuration_fingerprint\":{},",
                "\"gap_backfill_config\":{},",
                "\"started_at_utc\":{},\"connection_attempts\":{},",
                "\"reconnects\":{},\"gap_markers\":{},\"frames_received\":{},",
                "\"gap_backfill_attempts\":{},\"gap_backfill_succeeded\":{},",
                "\"gap_backfill_failed\":{},\"gap_backfill_pages\":{},",
                "\"gap_backfill_observations\":{},\"gap_backfill_events\":{},",
                "\"replay_publications\":{},\"sealed_replay_events\":{},",
                "\"observations_received\":{},\"semantic_duplicates\":{},",
                "\"canonical_events_written\":{},\"quarantined_frames\":{},",
                "\"dedupe_window_resets\":{},\"last_receipt_id\":{},",
                "\"last_provider_at_utc\":{},\"last_received_at_utc\":{},",
                "\"last_gap_id\":{},\"last_gap_status\":{},",
                "\"last_gap_reconciled_at_utc\":{},",
                "\"last_replay_fingerprint\":{},\"last_replay_published_at_utc\":{},",
                "\"last_error\":{},\"orders_permitted\":false,",
                "\"truth_status\":\"external-source-observations-not-canonical-truth\",",
                "\"recent\":[{}]}}\n"
            ),
            self.state,
            running,
            credentials_configured,
            feed,
            symbols,
            config_fingerprint,
            gap_backfill_config,
            option_timestamp_json(self.started_at_utc.as_ref()),
            self.connection_attempts,
            self.reconnects,
            self.gap_markers,
            self.frames_received,
            self.gap_backfill_attempts,
            self.gap_backfill_succeeded,
            self.gap_backfill_failed,
            self.gap_backfill_pages,
            self.gap_backfill_observations,
            self.gap_backfill_events,
            self.replay_publications,
            self.sealed_replay_events,
            self.observations_received,
            self.semantic_duplicates,
            self.canonical_events_written,
            self.quarantined_frames,
            self.dedupe_window_resets,
            option_string_json(self.last_receipt_id.as_deref()),
            option_timestamp_json(self.last_provider_at_utc.as_ref()),
            option_timestamp_json(self.last_received_at_utc.as_ref()),
            option_string_json(self.last_gap_id.as_deref()),
            option_string_json(self.last_gap_status.as_deref()),
            option_timestamp_json(self.last_gap_reconciled_at_utc.as_ref()),
            option_string_json(self.last_replay_fingerprint.as_deref()),
            option_timestamp_json(self.last_replay_published_at_utc.as_ref()),
            option_string_json(self.last_error.as_deref()),
            recent,
        )
    }
}

fn option_string_json(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_owned(),
        |text| format!("\"{}\"", json_escape(text)),
    )
}

fn option_timestamp_json(value: Option<&Timestamp>) -> String {
    value.map_or_else(|| "null".to_owned(), |at| format!("\"{at}\""))
}

#[derive(Debug, Clone)]
struct GapInterval {
    gap_id: String,
    connection_id: String,
    attempt: u64,
    started_at_utc: Timestamp,
    detected_at_utc: Timestamp,
}

#[derive(Debug, Clone, Default)]
struct GapBackfillSummary {
    status: String,
    pages: u64,
    observations: u64,
    canonical_events: u64,
    provider_statuses: BTreeSet<u16>,
    truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalReplayPublication {
    pub publication_fingerprint: String,
    pub published_at_utc: Timestamp,
    pub event_count: usize,
    pub symbol_count: usize,
    pub partition_count: usize,
}

impl ExternalReplayPublication {
    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"publication_fingerprint\":\"{}\",",
                "\"published_at_utc\":\"{}\",\"event_count\":{},",
                "\"symbol_count\":{},\"partition_count\":{},",
                "\"provider_id\":\"alpaca-market-data\",",
                "\"truth_status\":\"sealed-external-source-observations-not-canonical-truth\",",
                "\"orders_permitted\":false}}\n"
            ),
            self.publication_fingerprint,
            self.published_at_utc,
            self.event_count,
            self.symbol_count,
            self.partition_count,
        )
    }
}

#[derive(Debug, Clone)]
pub struct LiveMarketSupervisor {
    archive: LocalArchive,
    helper_script: PathBuf,
    history_helper_script: PathBuf,
    fingerprints: Fingerprints,
    health: Arc<Mutex<LiveMarketHealth>>,
    running: Arc<AtomicBool>,
    stop_requested: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

/// Secret-free operational counters used by the private preflight console.
/// This deliberately exposes observations and recovery evidence, never
/// credentials or an order-capable surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveMarketOperationsSnapshot {
    pub state: String,
    pub running: bool,
    pub feed: Option<String>,
    pub connection_attempts: u64,
    pub frames_received: u64,
    pub observations_received: u64,
    pub gap_markers: u64,
    pub gap_backfill_failed: u64,
    pub quarantined_frames: u64,
    pub last_received_at_utc: Option<Timestamp>,
    pub last_error: Option<String>,
}

impl LiveMarketSupervisor {
    #[must_use]
    pub fn new(
        archive: LocalArchive,
        helper_script: PathBuf,
        history_helper_script: PathBuf,
        fingerprints: Fingerprints,
    ) -> Self {
        Self {
            archive,
            helper_script,
            history_helper_script,
            fingerprints,
            health: Arc::new(Mutex::new(LiveMarketHealth::default())),
            running: Arc::new(AtomicBool::new(false)),
            stop_requested: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
        }
    }

    pub fn start(
        &self,
        config: LiveMarketConfig,
        credentials: AlpacaCredentialPair,
    ) -> Result<(), DomainError> {
        if !self.helper_script.is_file() {
            return Err(DomainError(
                "the reviewed Alpaca stream helper is unavailable".to_owned(),
            ));
        }
        if config.gap_backfill_enabled
            && config.feed != "test"
            && !self.history_helper_script.is_file()
        {
            return Err(DomainError(
                "the reviewed Alpaca historical recovery helper is unavailable".to_owned(),
            ));
        }
        self.running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| DomainError("the live market observer is already running".to_owned()))?;
        self.stop_requested.store(false, Ordering::Release);
        let started_at_utc = Timestamp::now_utc()?;
        self.publish_config(&config, &started_at_utc)?;
        self.health
            .lock()
            .map_err(|_| DomainError("live market health lock is poisoned".to_owned()))?
            .reset(config.clone(), started_at_utc);
        let supervisor = self.clone();
        thread::Builder::new()
            .name("market-radar-alpaca-observer".to_owned())
            .spawn(move || supervisor.run(config, credentials))
            .map_err(|error| {
                self.running.store(false, Ordering::Release);
                DomainError(format!("live market observer could not start: {error}"))
            })?;
        Ok(())
    }

    pub fn stop(&self) -> Result<(), DomainError> {
        self.stop_requested.store(true, Ordering::Release);
        if let Some(child) = self
            .child
            .lock()
            .map_err(|_| DomainError("live transport child lock is poisoned".to_owned()))?
            .as_mut()
        {
            let _ignored = child.kill();
        }
        if let Ok(mut health) = self.health.lock() {
            health.state = "stopping";
        }
        Ok(())
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    pub fn health_json(&self, credentials_configured: bool) -> Result<String, DomainError> {
        Ok(self
            .health
            .lock()
            .map_err(|_| DomainError("live market health lock is poisoned".to_owned()))?
            .to_json(self.is_running(), credentials_configured))
    }

    pub fn operations_snapshot(&self) -> Result<LiveMarketOperationsSnapshot, DomainError> {
        let health = self
            .health
            .lock()
            .map_err(|_| DomainError("live market health lock is poisoned".to_owned()))?;
        Ok(LiveMarketOperationsSnapshot {
            state: health.state.to_owned(),
            running: self.is_running(),
            feed: health.config.as_ref().map(|config| config.feed.clone()),
            connection_attempts: health.connection_attempts,
            frames_received: health.frames_received,
            observations_received: health.observations_received,
            gap_markers: health.gap_markers,
            gap_backfill_failed: health.gap_backfill_failed,
            quarantined_frames: health.quarantined_frames,
            last_received_at_utc: health.last_received_at_utc.clone(),
            last_error: health.last_error.clone(),
        })
    }

    pub fn session_quality_json(&self) -> Result<String, DomainError> {
        let health = self
            .health
            .lock()
            .map_err(|_| DomainError("live market health lock is poisoned".to_owned()))?;
        let observations_ok = health.observations_received > 0;
        let quarantine_ok = health.quarantined_frames == 0;
        let recovery_ok = health.gap_markers == 0
            || (health.gap_backfill_failed == 0
                && health.gap_backfill_succeeded == health.gap_markers);
        let status = if observations_ok && quarantine_ok && recovery_ok {
            "pass"
        } else {
            "review-required"
        };
        Ok(format!(
            concat!(
                "{{\"schema_version\":\"market-session-quality-v1\",",
                "\"status\":\"{}\",\"checks\":[",
                "{{\"control_id\":\"MR-SESSION-DATA-001\",\"status\":\"{}\"}},",
                "{{\"control_id\":\"MR-SESSION-QUARANTINE-001\",\"status\":\"{}\"}},",
                "{{\"control_id\":\"MR-SESSION-GAP-001\",\"status\":\"{}\"}}],",
                "\"counts\":{{\"frames\":{},\"observations\":{},\"gaps\":{},",
                "\"gap_recoveries\":{},\"gap_failures\":{},\"quarantined\":{},",
                "\"semantic_duplicates\":{},\"canonical_events\":{}}}}}"
            ),
            status,
            if observations_ok { "pass" } else { "fail" },
            if quarantine_ok { "pass" } else { "fail" },
            if recovery_ok { "pass" } else { "fail" },
            health.frames_received,
            health.observations_received,
            health.gap_markers,
            health.gap_backfill_succeeded,
            health.gap_backfill_failed,
            health.quarantined_frames,
            health.semantic_duplicates,
            health.canonical_events_written,
        ))
    }

    /// Restore only the minimum non-secret context required to seal a session
    /// after a service restart. It never starts a transport or reconstructs
    /// counters that were not durably observed.
    pub fn restore_replay_context(
        &self,
        config: LiveMarketConfig,
        session_started_at_utc: Timestamp,
    ) -> Result<(), DomainError> {
        if self.is_running() {
            return Err(DomainError(
                "cannot restore replay context while the observer is running".to_owned(),
            ));
        }
        let mut health = self
            .health
            .lock()
            .map_err(|_| DomainError("live market health lock is poisoned".to_owned()))?;
        if health.config.is_none() {
            health.config = Some(config);
            health.started_at_utc = Some(session_started_at_utc);
        }
        Ok(())
    }

    pub fn publish_external_replay(&self) -> Result<ExternalReplayPublication, DomainError> {
        if self.is_running() {
            return Err(DomainError(
                "stop the observer before sealing a replay snapshot".to_owned(),
            ));
        }
        let (config, session_started_at_utc) = {
            let health = self
                .health
                .lock()
                .map_err(|_| DomainError("live market health lock is poisoned".to_owned()))?;
            (
                health.config.clone().ok_or_else(|| {
                    DomainError("no observed market session is available".to_owned())
                })?,
                health.started_at_utc.clone().ok_or_else(|| {
                    DomainError("observed market session lacks a start time".to_owned())
                })?,
            )
        };
        let allowed_subjects = config
            .symbols
            .iter()
            .map(|symbol| format!("listing:provider-projection:alpaca:{symbol}"))
            .collect::<BTreeSet<_>>();
        let mut semantic = BTreeMap::<Vec<u8>, CanonicalEvent>::new();
        for event in self.archive.read_intake_events()? {
            if !allowed_subjects.contains(&event.subject_id)
                || event.first_seen_at_utc < session_started_at_utc
                || !(event
                    .source_url
                    .starts_with("wss://stream.data.alpaca.markets/")
                    || event.source_url.starts_with("https://data.alpaca.markets/"))
            {
                continue;
            }
            let identity = encode_fields(&[
                event.kind.token(),
                &event.subject_id,
                event.occurred_at_utc.as_ref().map_or("", Timestamp::as_str),
                &event.measure,
                &event.value,
            ]);
            if let Some(existing) = semantic.get_mut(&identity) {
                existing
                    .receipt_ids
                    .extend(event.receipt_ids.iter().cloned());
                existing
                    .source_artifact_ids
                    .extend(event.source_artifact_ids.iter().cloned());
                if event.first_seen_at_utc < existing.first_seen_at_utc {
                    existing.first_seen_at_utc = event.first_seen_at_utc;
                    existing.received_at_utc = event.received_at_utc;
                    existing.source_url = event.source_url;
                }
            } else {
                semantic.insert(identity, event);
            }
        }
        if semantic.is_empty() {
            return Err(DomainError(
                "no accepted external observations are available to publish".to_owned(),
            ));
        }
        let mut partitions = BTreeMap::<String, Vec<CanonicalEvent>>::new();
        for event in semantic.into_values() {
            partitions
                .entry(event.first_seen_at_utc.date().to_owned())
                .or_default()
                .push(event);
        }
        let published_at_utc = Timestamp::now_utc()?;
        let mut pack_fingerprints = Vec::new();
        let mut event_count = 0_usize;
        let mut published_symbols = BTreeSet::new();
        for (knowledge_date, events) in &partitions {
            let pack = self.archive.write_external_replay_pack(
                "alpaca-market-data",
                knowledge_date,
                events,
            )?;
            pack_fingerprints.push(format!("sha256:{}", pack.content_sha256));
            event_count = event_count.saturating_add(events.len());
            let mut by_subject = BTreeMap::<String, Vec<CanonicalEvent>>::new();
            for event in events {
                by_subject
                    .entry(event.subject_id.clone())
                    .or_default()
                    .push(event.clone());
            }
            for (subject, subject_events) in by_subject {
                published_symbols.insert(subject.clone());
                let pack = self.archive.write_external_entity_replay_pack(
                    "alpaca-market-data",
                    &subject,
                    "market-observation",
                    knowledge_date,
                    &subject_events,
                )?;
                pack_fingerprints.push(format!("sha256:{}", pack.content_sha256));
            }
        }
        pack_fingerprints.sort();
        let fingerprint_fields = pack_fingerprints
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let publication_fingerprint = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                &config.fingerprint,
                &sha256_hex(&encode_fields(&fingerprint_fields)),
                &event_count.to_string(),
                published_at_utc.as_str(),
            ]))
        );
        let pack_json = pack_fingerprints
            .iter()
            .map(|value| format!("\"{value}\""))
            .collect::<Vec<_>>()
            .join(",");
        let manifest = format!(
            concat!(
                "{{\"schema_version\":\"external-replay-publication-v1\",",
                "\"publication_fingerprint\":\"{}\",",
                "\"published_at_utc\":\"{}\",\"provider_id\":\"alpaca-market-data\",",
                "\"feed\":\"{}\",\"configuration_fingerprint\":\"{}\",",
                "\"session_started_at_utc\":\"{}\",",
                "\"event_count\":{},\"symbol_count\":{},\"partition_count\":{},",
                "\"pack_fingerprints\":[{}],",
                "\"truth_status\":\"sealed-external-source-observations-not-canonical-truth\",",
                "\"orders_permitted\":false}}\n"
            ),
            publication_fingerprint,
            published_at_utc,
            config.feed,
            config.fingerprint,
            session_started_at_utc,
            event_count,
            published_symbols.len(),
            partitions.len(),
            pack_json,
        );
        let path = PathBuf::from(format!(
            "warm/replay-external/publications/knowledge_date={}/{}.json",
            published_at_utc.date(),
            publication_fingerprint.trim_start_matches("sha256:")
        ));
        self.archive
            .put_immutable_object(&path, manifest.as_bytes(), "application/json", 1)?;
        if let Ok(mut health) = self.health.lock() {
            health.replay_publications = health.replay_publications.saturating_add(1);
            health.sealed_replay_events = event_count as u64;
            health.last_replay_fingerprint = Some(publication_fingerprint.clone());
            health.last_replay_published_at_utc = Some(published_at_utc.clone());
        }
        Ok(ExternalReplayPublication {
            publication_fingerprint,
            published_at_utc,
            event_count,
            symbol_count: published_symbols.len(),
            partition_count: partitions.len(),
        })
    }

    fn publish_config(
        &self,
        config: &LiveMarketConfig,
        activated_at_utc: &Timestamp,
    ) -> Result<(), DomainError> {
        let digest = config.fingerprint.trim_start_matches("sha256:");
        let content = format!(
            "{{\"activated_at_utc\":\"{}\",\"configuration\":{}}}\n",
            activated_at_utc,
            config.to_json().trim()
        );
        let key = PathBuf::from(format!("runtime/live-market/config/{digest}.json"));
        self.archive
            .put_immutable_object(&key, content.as_bytes(), "application/json", 1)?;
        self.archive.replace_index(
            Path::new("runtime/live-market/active.mrindex"),
            format!("{}\n", config.fingerprint).as_bytes(),
        )
    }

    fn run(self, config: LiveMarketConfig, credentials: AlpacaCredentialPair) {
        let mut consecutive_failures = 0_u32;
        let session_started = Timestamp::now_utc()
            .map(|value| value.to_string())
            .unwrap_or_else(|_| "time-unavailable".to_owned());
        let session_counter = LIVE_SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let session_id = sha256_hex(&encode_fields(&[
            &config.fingerprint,
            &session_started,
            &std::process::id().to_string(),
            &session_counter.to_string(),
        ]));
        while !self.stop_requested.load(Ordering::Acquire) {
            let attempt = self
                .health
                .lock()
                .map(|mut health| {
                    health.connection_attempts = health.connection_attempts.saturating_add(1);
                    health.state = if health.connection_attempts == 1 {
                        "connecting"
                    } else {
                        "reconnecting"
                    };
                    health.connection_attempts
                })
                .unwrap_or(1);
            let connection_digest =
                sha256_hex(&encode_fields(&[&session_id, &attempt.to_string()]));
            let connection_id = connection_digest[..24].to_owned();
            let frames_before_connection = self
                .health
                .lock()
                .map(|health| health.frames_received)
                .unwrap_or(0);
            let result = self.run_connection(&config, &credentials, &connection_id);
            if self.stop_requested.load(Ordering::Acquire) {
                break;
            }
            if self
                .health
                .lock()
                .map(|health| health.frames_received > frames_before_connection)
                .unwrap_or(false)
            {
                consecutive_failures = 0;
            }
            consecutive_failures = consecutive_failures.saturating_add(1);
            let now = Timestamp::now_utc().ok();
            let gap_started_at_utc = self
                .health
                .lock()
                .ok()
                .and_then(|health| health.last_received_at_utc.clone())
                .or_else(|| now.clone());
            if let Ok(mut health) = self.health.lock() {
                health.reconnects = health.reconnects.saturating_add(1);
                health.gap_markers = health.gap_markers.saturating_add(1);
                health.last_error = Some(match result {
                    Ok(()) => "provider connection ended; a reconnect gap was recorded".to_owned(),
                    Err(_) => "provider transport failed; a reconnect gap was recorded".to_owned(),
                });
                health.state = "reconnecting";
            }
            let gap = now.as_ref().and_then(|detected_at_utc| {
                gap_started_at_utc.as_ref().and_then(|started_at_utc| {
                    self.write_gap_marker(
                        &config,
                        &connection_id,
                        attempt,
                        started_at_utc,
                        detected_at_utc,
                    )
                    .ok()
                })
            });
            if consecutive_failures >= config.max_reconnect_attempts {
                if let Ok(mut health) = self.health.lock() {
                    health.state = "degraded";
                    health.last_error = Some(
                        "reconnect limit reached; review credentials, entitlement, and archived gaps"
                            .to_owned(),
                    );
                }
                break;
            }
            let backoff_seconds = 1_u64 << consecutive_failures.min(5);
            for _ in 0..backoff_seconds.saturating_mul(4) {
                if self.stop_requested.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(250));
            }
            if self.stop_requested.load(Ordering::Acquire) {
                break;
            }
            if let Some(gap) = gap {
                let recovered_at_utc = match Timestamp::now_utc() {
                    Ok(value) => value,
                    Err(_) => continue,
                };
                let summary = self.run_gap_backfill(&config, &credentials, &gap, &recovered_at_utc);
                self.record_gap_backfill(&gap, &recovered_at_utc, summary);
            }
        }
        if let Ok(mut child) = self.child.lock() {
            if let Some(process) = child.as_mut() {
                let _ignored = process.kill();
            }
            if let Some(mut process) = child.take() {
                let _ignored = process.wait();
            }
        }
        if let Ok(mut health) = self.health.lock()
            && health.state != "degraded"
        {
            health.state = "stopped";
        }
        self.running.store(false, Ordering::Release);
    }

    fn run_connection(
        &self,
        config: &LiveMarketConfig,
        credentials: &AlpacaCredentialPair,
        connection_id: &str,
    ) -> Result<(), DomainError> {
        let adapter = AlpacaMarketDataAdapter::new(&config.feed)?;
        let mut fingerprints = self.fingerprints.clone();
        fingerprints.insert_sha256("live_market_configuration", config.fingerprint.clone());
        let ingestion = MarketDataIngestion::new(self.archive.clone(), adapter, fingerprints);
        let mut child = Command::new("python3")
            .arg(&self.helper_script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| DomainError("Alpaca stream helper could not start".to_owned()))?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| DomainError("Alpaca stream helper input is unavailable".to_owned()))?;
        write_bootstrap(&mut input, config, credentials)?;
        drop(input);
        let output = child
            .stdout
            .take()
            .ok_or_else(|| DomainError("Alpaca stream helper output is unavailable".to_owned()))?;
        *self
            .child
            .lock()
            .map_err(|_| DomainError("live transport child lock is poisoned".to_owned()))? =
            Some(child);
        let mut reader = BufReader::new(output);
        let mut source_cursor = 0_u64;
        loop {
            if self.stop_requested.load(Ordering::Acquire) {
                break;
            }
            let Some(frame) = read_transport_frame(&mut reader)? else {
                break;
            };
            source_cursor = source_cursor.saturating_add(1);
            let received_at_utc = Timestamp::now_utc()?;
            let outcome = ingestion.ingest_frame(
                &frame,
                received_at_utc.clone(),
                connection_id,
                source_cursor,
            )?;
            if let Ok(mut health) = self.health.lock() {
                health.state = "running";
                health.last_error = None;
                health.record_outcome(outcome, received_at_utc);
            }
        }
        let mut child = self
            .child
            .lock()
            .map_err(|_| DomainError("live transport child lock is poisoned".to_owned()))?
            .take();
        if let Some(process) = child.as_mut() {
            let _ignored = process.wait();
        }
        Ok(())
    }

    fn run_gap_backfill(
        &self,
        config: &LiveMarketConfig,
        credentials: &AlpacaCredentialPair,
        gap: &GapInterval,
        recovered_at_utc: &Timestamp,
    ) -> Result<GapBackfillSummary, DomainError> {
        if !config.gap_backfill_enabled {
            return Ok(GapBackfillSummary {
                status: "disabled-by-config".to_owned(),
                ..GapBackfillSummary::default()
            });
        }
        if config.feed == "test" {
            return Ok(GapBackfillSummary {
                status: "unsupported-test-feed".to_owned(),
                ..GapBackfillSummary::default()
            });
        }
        let historical_feed = if config.feed == "iex" { "iex" } else { "sip" };
        let symbol_cap = usize::try_from(config.gap_backfill_max_symbols)
            .map_err(|_| DomainError("historical symbol cap is invalid".to_owned()))?;
        let symbols = config
            .symbols
            .iter()
            .take(symbol_cap)
            .cloned()
            .collect::<Vec<_>>();
        let adapter = AlpacaMarketDataAdapter::new(historical_feed)?;
        let mut fingerprints = self.fingerprints.clone();
        fingerprints.insert_sha256("live_market_configuration", config.fingerprint.clone());
        let ingestion = MarketDataIngestion::new(self.archive.clone(), adapter, fingerprints);
        let mut child = Command::new("python3")
            .arg(&self.history_helper_script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| DomainError("Alpaca history helper could not start".to_owned()))?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| DomainError("Alpaca history helper input is unavailable".to_owned()))?;
        write_history_bootstrap(
            &mut input,
            config,
            historical_feed,
            &symbols,
            &gap.started_at_utc,
            recovered_at_utc,
            credentials,
        )?;
        drop(input);
        let output = child
            .stdout
            .take()
            .ok_or_else(|| DomainError("Alpaca history helper output is unavailable".to_owned()))?;
        *self
            .child
            .lock()
            .map_err(|_| DomainError("live transport child lock is poisoned".to_owned()))? =
            Some(child);
        let mut reader = BufReader::new(output);
        let mut summary = GapBackfillSummary::default();
        let mut failure = None;
        loop {
            if self.stop_requested.load(Ordering::Acquire) {
                failure = Some(DomainError("historical recovery was stopped".to_owned()));
                break;
            }
            let page = match read_historical_page(&mut reader) {
                Ok(Some(value)) => value,
                Ok(None) => break,
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            };
            let received_at_utc = match Timestamp::now_utc() {
                Ok(value) => value,
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            };
            match ingestion.ingest_historical_page(&gap.gap_id, &page.0, &page.1, received_at_utc) {
                Ok(outcome) => {
                    summary.pages = summary.pages.saturating_add(1);
                    summary.observations = summary
                        .observations
                        .saturating_add(outcome.observation_count as u64);
                    summary.canonical_events = summary
                        .canonical_events
                        .saturating_add(outcome.canonical_event_count as u64);
                    summary.provider_statuses.insert(outcome.status_code);
                    summary.truncated |= outcome.truncated;
                }
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        let mut child = self
            .child
            .lock()
            .map_err(|_| DomainError("live transport child lock is poisoned".to_owned()))?
            .take();
        let exit_success = if let Some(process) = child.as_mut() {
            process
                .wait()
                .map(|status| status.success())
                .unwrap_or(false)
        } else {
            false
        };
        if let Some(error) = failure {
            return Err(error);
        }
        if !exit_success {
            return Err(DomainError(
                "historical recovery transport ended before successful completion".to_owned(),
            ));
        }
        summary.status = if summary.provider_statuses.contains(&401) {
            "authentication-failed"
        } else if summary.provider_statuses.contains(&403) {
            "entitlement-denied"
        } else if summary.provider_statuses.contains(&429) {
            "rate-limited"
        } else if summary
            .provider_statuses
            .iter()
            .any(|status| *status != 200)
        {
            "provider-error"
        } else if summary.truncated || config.symbols.len() > symbols.len() {
            "partial-cap-reached"
        } else {
            "recovered"
        }
        .to_owned();
        Ok(summary)
    }

    fn record_gap_backfill(
        &self,
        gap: &GapInterval,
        reconciled_at_utc: &Timestamp,
        result: Result<GapBackfillSummary, DomainError>,
    ) {
        let (summary, error) = match result {
            Ok(summary) => (summary, None),
            Err(_) => (
                GapBackfillSummary {
                    status: "transport-or-validation-error".to_owned(),
                    ..GapBackfillSummary::default()
                },
                Some("bounded historical recovery failed; archived gap remains unresolved"),
            ),
        };
        if let Ok(mut health) = self.health.lock() {
            health.gap_backfill_attempts = health.gap_backfill_attempts.saturating_add(1);
            if summary.status == "recovered" {
                health.gap_backfill_succeeded = health.gap_backfill_succeeded.saturating_add(1);
            } else {
                health.gap_backfill_failed = health.gap_backfill_failed.saturating_add(1);
            }
            health.gap_backfill_pages = health.gap_backfill_pages.saturating_add(summary.pages);
            health.gap_backfill_observations = health
                .gap_backfill_observations
                .saturating_add(summary.observations);
            health.gap_backfill_events = health
                .gap_backfill_events
                .saturating_add(summary.canonical_events);
            health.last_gap_id = Some(gap.gap_id.clone());
            health.last_gap_status = Some(summary.status.clone());
            health.last_gap_reconciled_at_utc = Some(reconciled_at_utc.clone());
            if let Some(message) = error {
                health.last_error = Some(message.to_owned());
            }
        }
        let statuses = summary
            .provider_statuses
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let resolution = format!(
            concat!(
                "{{\"schema_version\":\"market-gap-resolution-v1\",",
                "\"gap_id\":\"{}\",\"provider_id\":\"alpaca-market-data\",",
                "\"connection_id\":\"{}\",\"attempt\":{},",
                "\"started_at_utc\":\"{}\",\"detected_at_utc\":\"{}\",",
                "\"reconciled_at_utc\":\"{}\",\"status\":\"{}\",",
                "\"pages_receipted\":{},\"observations_accepted\":{},",
                "\"canonical_events_written\":{},\"provider_statuses\":[{}],",
                "\"truncated\":{}}}\n"
            ),
            gap.gap_id,
            gap.connection_id,
            gap.attempt,
            gap.started_at_utc,
            gap.detected_at_utc,
            reconciled_at_utc,
            summary.status,
            summary.pages,
            summary.observations,
            summary.canonical_events,
            statuses,
            summary.truncated
        );
        let digest = sha256_hex(resolution.as_bytes());
        let path = PathBuf::from(format!(
            "warm/gaps/knowledge_date={}/provider=alpaca-market-data/resolutions/{digest}.json",
            reconciled_at_utc.date()
        ));
        let _ignored =
            self.archive
                .put_immutable_object(&path, resolution.as_bytes(), "application/json", 1);
    }

    fn write_gap_marker(
        &self,
        config: &LiveMarketConfig,
        connection_id: &str,
        attempt: u64,
        started_at_utc: &Timestamp,
        detected_at_utc: &Timestamp,
    ) -> Result<GapInterval, DomainError> {
        let gap_id = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                connection_id,
                &attempt.to_string(),
                started_at_utc.as_str(),
                detected_at_utc.as_str(),
                &config.fingerprint,
            ]))
        );
        let marker = format!(
            concat!(
                "{{\"schema_version\":\"market-gap-v2\",\"gap_id\":\"{}\",",
                "\"provider_id\":",
                "\"alpaca-market-data\",\"connection_id\":\"{}\",",
                "\"started_at_utc\":\"{}\",\"detected_at_utc\":\"{}\",",
                "\"attempt\":{},",
                "\"configuration_fingerprint\":\"{}\",",
                "\"backfill_status\":\"pending-bounded-recovery\"}}\n"
            ),
            gap_id, connection_id, started_at_utc, detected_at_utc, attempt, config.fingerprint
        );
        let digest = sha256_hex(marker.as_bytes());
        let path = PathBuf::from(format!(
            "warm/gaps/knowledge_date={}/provider=alpaca-market-data/{digest}.json",
            detected_at_utc.date()
        ));
        self.archive
            .put_immutable_object(&path, marker.as_bytes(), "application/json", 1)?;
        Ok(GapInterval {
            gap_id,
            connection_id: connection_id.to_owned(),
            attempt,
            started_at_utc: started_at_utc.clone(),
            detected_at_utc: detected_at_utc.clone(),
        })
    }
}

fn write_bootstrap(
    writer: &mut impl Write,
    config: &LiveMarketConfig,
    credentials: &AlpacaCredentialPair,
) -> Result<(), DomainError> {
    let symbols = config
        .symbols
        .iter()
        .map(|symbol| format!("\"{}\"", json_escape(symbol)))
        .collect::<Vec<_>>()
        .join(",");
    let config_json = format!(
        "{{\"feed\":\"{}\",\"symbols\":[{}],\"timeout_seconds\":{}}}",
        config.feed, symbols, config.timeout_seconds
    );
    for field in [
        credentials
            .key_id_utf8()
            .map_err(|error| DomainError(error.to_string()))?
            .as_bytes(),
        credentials
            .secret_key_utf8()
            .map_err(|error| DomainError(error.to_string()))?
            .as_bytes(),
        config_json.as_bytes(),
    ] {
        let length = u32::try_from(field.len())
            .map_err(|_| DomainError("transport bootstrap field is too large".to_owned()))?;
        writer.write_all(&length.to_be_bytes())?;
        writer.write_all(field)?;
    }
    writer.flush()?;
    Ok(())
}

fn write_history_bootstrap(
    writer: &mut impl Write,
    config: &LiveMarketConfig,
    historical_feed: &str,
    symbols: &[String],
    started_at_utc: &Timestamp,
    recovered_at_utc: &Timestamp,
    credentials: &AlpacaCredentialPair,
) -> Result<(), DomainError> {
    let symbols = symbols
        .iter()
        .map(|symbol| format!("\"{}\"", json_escape(symbol)))
        .collect::<Vec<_>>()
        .join(",");
    let config_json = format!(
        concat!(
            "{{\"feed\":\"{}\",\"symbols\":[{}],",
            "\"start\":\"{}\",\"end\":\"{}\",\"limit\":{},",
            "\"max_pages_per_kind\":{},\"timeout_seconds\":{},",
            "\"max_response_bytes\":{}}}"
        ),
        historical_feed,
        symbols,
        started_at_utc,
        recovered_at_utc,
        config.gap_backfill_page_limit,
        config.gap_backfill_max_pages,
        config.timeout_seconds,
        MAX_HISTORY_PAGE_BYTES,
    );
    for field in [
        credentials
            .key_id_utf8()
            .map_err(|error| DomainError(error.to_string()))?
            .as_bytes(),
        credentials
            .secret_key_utf8()
            .map_err(|error| DomainError(error.to_string()))?
            .as_bytes(),
        config_json.as_bytes(),
    ] {
        let length = u32::try_from(field.len())
            .map_err(|_| DomainError("history bootstrap field is too large".to_owned()))?;
        writer.write_all(&length.to_be_bytes())?;
        writer.write_all(field)?;
    }
    writer.flush()?;
    Ok(())
}

fn read_historical_page(
    reader: &mut impl Read,
) -> Result<Option<(HistoricalPageMetadata, Vec<u8>)>, DomainError> {
    let mut metadata_length_bytes = [0_u8; 4];
    match reader.read_exact(&mut metadata_length_bytes) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let metadata_length = u32::from_be_bytes(metadata_length_bytes) as usize;
    if metadata_length == 0 || metadata_length > MAX_HISTORY_METADATA_BYTES {
        return Err(DomainError(
            "historical page metadata is outside reviewed byte bounds".to_owned(),
        ));
    }
    let mut metadata_bytes = vec![0_u8; metadata_length];
    reader.read_exact(&mut metadata_bytes)?;
    let value = JsonParser::parse(&metadata_bytes)?;
    let JsonValue::Object(fields) = &value else {
        return Err(DomainError(
            "historical page metadata must be an object".to_owned(),
        ));
    };
    let expected = [
        "schema_version",
        "status",
        "kind",
        "symbol",
        "page",
        "has_more",
        "truncated",
    ];
    if fields.len() != expected.len() || expected.iter().any(|key| !fields.contains_key(*key)) {
        return Err(DomainError(
            "historical page metadata has unexpected fields".to_owned(),
        ));
    }
    if value.required_string("schema_version")? != "alpaca-history-page-v1" {
        return Err(DomainError(
            "historical page metadata version is unsupported".to_owned(),
        ));
    }
    let status_code = u16::try_from(value.required_u64("status")?)
        .map_err(|_| DomainError("historical status code is invalid".to_owned()))?;
    if !(100..=599).contains(&status_code) {
        return Err(DomainError("historical status code is invalid".to_owned()));
    }
    let kind = value.required_string("kind")?.to_owned();
    let symbol = value.required_string("symbol")?.to_owned();
    validate_symbol(&symbol)?;
    if !matches!(kind.as_str(), "trades" | "quotes") {
        return Err(DomainError(
            "historical page kind is unsupported".to_owned(),
        ));
    }
    let page = u32::try_from(value.required_u64("page")?)
        .map_err(|_| DomainError("historical page number is invalid".to_owned()))?;
    if page == 0 || page > 20 {
        return Err(DomainError("historical page number is invalid".to_owned()));
    }
    let has_more = value.required_bool("has_more")?;
    let truncated = value.required_bool("truncated")?;
    if truncated && !has_more {
        return Err(DomainError(
            "truncated historical metadata must report more pages".to_owned(),
        ));
    }
    let mut body_length_bytes = [0_u8; 4];
    reader.read_exact(&mut body_length_bytes)?;
    let body_length = u32::from_be_bytes(body_length_bytes) as usize;
    if body_length > MAX_HISTORY_PAGE_BYTES {
        return Err(DomainError(
            "historical page body is outside reviewed byte bounds".to_owned(),
        ));
    }
    let mut body = vec![0_u8; body_length];
    reader.read_exact(&mut body)?;
    Ok(Some((
        HistoricalPageMetadata {
            status_code,
            kind,
            symbol,
            page,
            has_more,
            truncated,
        },
        body,
    )))
}

fn read_transport_frame(reader: &mut impl Read) -> Result<Option<Vec<u8>>, DomainError> {
    let mut length_bytes = [0_u8; 4];
    match reader.read_exact(&mut length_bytes) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let length = u32::from_be_bytes(length_bytes) as usize;
    if length == 0 || length > MAX_TRANSPORT_FRAME_BYTES {
        return Err(DomainError(
            "transport frame is outside reviewed byte bounds".to_owned(),
        ));
    }
    let mut bytes = vec![0_u8; length];
    reader.read_exact(&mut bytes)?;
    Ok(Some(bytes))
}

fn normalize_provider_timestamp(value: &str) -> Result<Timestamp, DomainError> {
    let Some(without_z) = value.strip_suffix('Z') else {
        return Err(DomainError(
            "provider timestamp must be an RFC 3339 UTC value".to_owned(),
        ));
    };
    if let Some((_, fractional)) = without_z.split_once('.')
        && (fractional.is_empty() || !fractional.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(DomainError(
            "provider timestamp fractional seconds are invalid".to_owned(),
        ));
    }
    Timestamp::parse(value)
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

fn validate_alpaca_asset_id(value: &str) -> Result<(), DomainError> {
    if value.len() != 36
        || value.bytes().enumerate().any(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte != b'-'
            } else {
                !byte.is_ascii_hexdigit()
            }
        })
    {
        return Err(DomainError(
            "Alpaca asset ID must be a UUID-shaped identifier".to_owned(),
        ));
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
    Bool(bool),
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

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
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

    fn required_bool(&self, key: &str) -> Result<bool, DomainError> {
        self.object_value(key)?
            .as_bool()
            .ok_or_else(|| DomainError(format!("JSON field {key} must be a boolean")))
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
            Some(b't') => self.literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.literal(b"false", JsonValue::Bool(false)),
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
    fn market_recorder_calendar_is_bounded_dst_aware_and_exception_driven() {
        let config = MarketSessionRecorderConfig::parse(include_str!(
            "../../../config/v2-market-recorder.conf"
        ))
        .unwrap();
        assert!(config.enabled);
        assert_eq!(config.symbols, ["SPY", "AAPL", "MSFT"]);

        let winter = config.window_for_date("2026-12-18").unwrap().unwrap();
        assert_eq!(winter.opens_at_utc.as_str(), "2026-12-18T14:30:00.000000Z");
        assert_eq!(winter.closes_at_utc.as_str(), "2026-12-18T21:00:00.000000Z");
        assert!(!winter.early_close);

        let summer = config.window_for_date("2027-07-02").unwrap().unwrap();
        assert_eq!(summer.opens_at_utc.as_str(), "2027-07-02T13:30:00.000000Z");
        assert_eq!(summer.closes_at_utc.as_str(), "2027-07-02T20:00:00.000000Z");

        let early = config.window_for_date("2026-12-24").unwrap().unwrap();
        assert_eq!(early.closes_at_utc.as_str(), "2026-12-24T18:00:00.000000Z");
        assert!(early.early_close);
        assert!(config.window_for_date("2026-12-25").unwrap().is_none());
        assert!(config.window_for_date("2026-12-19").unwrap().is_none());
        assert!(config.window_for_date("2029-01-02").is_err());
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
    fn alpaca_assets_and_sec_claims_fuse_by_field_without_lookahead() {
        let root = temporary_root("multi-source-security-master");
        let archive = LocalArchive::new(&root).unwrap();
        let ingestion = SecurityMasterIngestion::new(archive.clone());
        ingestion
            .ingest(
                &SecCompanyTickerExchangeAdapter,
                br#"{"data":[[320193,"Apple Inc.","AAPL","Nasdaq"]]}"#,
                Timestamp::parse("2026-12-18T15:00:00Z").unwrap(),
            )
            .unwrap();
        let first_alpaca = ingestion
            .ingest(
                &AlpacaAssetAdapter,
                br#"[{"id":"b0b6dd9d-8b9b-48a9-ba46-b9d54906e415","class":"us_equity","exchange":"NASDAQ","symbol":"AAPL","name":"Apple Inc. Common Stock","status":"active","tradable":true,"marginable":true,"shortable":true,"easy_to_borrow":true,"fractionable":true,"attributes":[]}]"#,
                Timestamp::parse("2026-12-18T16:00:00Z").unwrap(),
            )
            .unwrap();
        assert_eq!(first_alpaca.snapshot.entries[0].tradable, Some(true));
        assert_eq!(first_alpaca.snapshot.entries[0].asset_class, "us_equity");
        ingestion
            .ingest(
                &AlpacaAssetAdapter,
                br#"[{"id":"b0b6dd9d-8b9b-48a9-ba46-b9d54906e415","class":"us_equity","exchange":"NASDAQ","symbol":"AAPL","name":"Apple Inc. Common Stock","status":"active","tradable":false,"marginable":false,"shortable":false,"easy_to_borrow":false,"fractionable":true,"attributes":[]}]"#,
                Timestamp::parse("2026-12-18T17:00:00Z").unwrap(),
            )
            .unwrap();

        let history = SecurityMasterRepository::new(archive)
            .load_history()
            .unwrap();
        assert_eq!(history.len(), 3);
        let policy = IdentityResolutionPolicy::parse(include_str!(
            "../../../config/v2-identity-resolution.conf"
        ))
        .unwrap();
        let before_alpaca = resolve_symbol_across_snapshots(
            &history,
            "AAPL",
            Timestamp::parse("2026-12-18T15:30:00Z").unwrap(),
            &policy,
        )
        .unwrap();
        assert_eq!(before_alpaca.candidate_count, 1);
        assert_eq!(before_alpaca.snapshots_considered, 1);

        let first_projection = resolve_symbol_across_snapshots(
            &history,
            "AAPL",
            Timestamp::parse("2026-12-18T16:30:00Z").unwrap(),
            &policy,
        )
        .unwrap();
        assert_eq!(
            first_projection.status,
            IdentityResolutionStatus::ResolvedProvisional
        );
        assert_eq!(first_projection.candidate_count, 2);
        assert_eq!(first_projection.identity_cluster_count, 1);
        let projection = first_projection.field_projection.unwrap();
        let company = projection
            .fields
            .iter()
            .find(|field| field.field == "company_name")
            .unwrap();
        assert_eq!(company.selected_value.as_deref(), Some("Apple Inc."));
        assert_eq!(company.agreement, "conflict");
        let venue = projection
            .fields
            .iter()
            .find(|field| field.field == "venue")
            .unwrap();
        assert_eq!(venue.agreement, "agreed");
        let tradable = projection
            .fields
            .iter()
            .find(|field| field.field == "tradable")
            .unwrap();
        assert_eq!(tradable.selected_value.as_deref(), Some("true"));

        let corrected = resolve_symbol_across_snapshots(
            &history,
            "AAPL",
            Timestamp::parse("2026-12-18T17:00:00.000001Z").unwrap(),
            &policy,
        )
        .unwrap();
        let corrected_tradable = corrected
            .field_projection
            .as_ref()
            .unwrap()
            .fields
            .iter()
            .find(|field| field.field == "tradable")
            .unwrap();
        assert_eq!(corrected_tradable.selected_value.as_deref(), Some("false"));
        assert!(corrected.to_json().contains("identity-resolution-v2"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn identity_resolution_is_knowledge_time_safe_and_never_rewrites_observations() {
        let policy = IdentityResolutionPolicy::parse(include_str!(
            "../../../config/v2-identity-resolution.conf"
        ))
        .unwrap();
        let received_at_utc = Timestamp::parse("2026-12-18T15:00:00Z").unwrap();
        let snapshot = SecurityMasterSnapshot::new(
            SecurityMasterSnapshotMetadata {
                provider_id: "sec-edgar-company-tickers-exchange".to_owned(),
                source_url: SecCompanyTickerExchangeAdapter::SOURCE_URL.to_owned(),
                received_at_utc: received_at_utc.clone(),
                computed_at_utc: Timestamp::parse("2026-12-18T15:00:00.000001Z").unwrap(),
                raw_artifact_id: format!("sha256:{}", "a".repeat(64)),
                receipt_id: format!("sha256:{}", "b".repeat(64)),
                duplicate_claim_count: 0,
            },
            vec![
                SecurityMasterClaim::from_sec_row(320_193, "Apple Inc.", "AAPL", "Nasdaq").unwrap(),
            ],
        )
        .unwrap();

        let resolution = snapshot
            .resolve_symbol(
                "AAPL",
                Timestamp::parse("2026-12-18T15:00:00.000002Z").unwrap(),
                &policy,
            )
            .unwrap();
        assert_eq!(
            resolution.status,
            IdentityResolutionStatus::ResolvedProvisional
        );
        assert_eq!(resolution.candidate_count, 1);
        assert_eq!(
            resolution.selected.as_ref().unwrap().claim.issuer_id,
            "issuer:sec-cik:0000320193"
        );
        assert_eq!(
            resolution.provider_subject_id,
            "listing:provider-projection:alpaca:AAPL"
        );
        let json = resolution.to_json();
        assert!(json.contains("\"observation_subject_rewritten\":false"));
        assert!(json.contains("\"orders_permitted\":false"));
        assert!(json.contains("\"provisional\":true"));
        assert!(json.contains("not-source-effective-time"));
        assert!(json.contains(&policy.fingerprint));

        let before_receipt = snapshot
            .resolve_symbol(
                "AAPL",
                Timestamp::parse("2026-12-18T14:59:59.999999Z").unwrap(),
                &policy,
            )
            .unwrap();
        assert_eq!(
            before_receipt.status,
            IdentityResolutionStatus::NotKnownAtCutoff
        );
        assert!(before_receipt.selected.is_none());
        assert!(before_receipt.candidates.is_empty());

        let unmatched = snapshot
            .resolve_symbol(
                "MSFT",
                Timestamp::parse("2026-12-18T15:00:01Z").unwrap(),
                &policy,
            )
            .unwrap();
        assert_eq!(unmatched.status, IdentityResolutionStatus::Unresolved);
        assert!(unmatched.selected.is_none());
        assert_eq!(unmatched.candidate_count, 0);
    }

    #[test]
    fn identity_resolution_retains_ambiguity_instead_of_guessing() {
        let policy = IdentityResolutionPolicy::parse(include_str!(
            "../../../config/v2-identity-resolution.conf"
        ))
        .unwrap();
        let snapshot = SecurityMasterSnapshot::new(
            SecurityMasterSnapshotMetadata {
                provider_id: "sec-edgar-company-tickers-exchange".to_owned(),
                source_url: SecCompanyTickerExchangeAdapter::SOURCE_URL.to_owned(),
                received_at_utc: Timestamp::parse("2026-12-18T15:00:00Z").unwrap(),
                computed_at_utc: Timestamp::parse("2026-12-18T15:00:00.000001Z").unwrap(),
                raw_artifact_id: format!("sha256:{}", "c".repeat(64)),
                receipt_id: format!("sha256:{}", "d".repeat(64)),
                duplicate_claim_count: 0,
            },
            vec![
                SecurityMasterClaim::from_sec_row(1, "One Corp", "DUAL", "NYSE").unwrap(),
                SecurityMasterClaim::from_sec_row(2, "Two Corp", "DUAL", "Nasdaq").unwrap(),
            ],
        )
        .unwrap();
        let resolution = snapshot
            .resolve_symbol(
                "DUAL",
                Timestamp::parse("2026-12-18T15:00:01Z").unwrap(),
                &policy,
            )
            .unwrap();
        assert_eq!(resolution.status, IdentityResolutionStatus::Ambiguous);
        assert_eq!(resolution.candidate_count, 2);
        assert_eq!(resolution.candidates.len(), 2);
        assert!(resolution.selected.is_none());
    }

    #[test]
    fn identity_resolution_policy_rejects_unreviewed_behavior() {
        let text = include_str!("../../../config/v2-identity-resolution.conf");
        let policy = IdentityResolutionPolicy::parse(text).unwrap();
        assert_eq!(policy.max_candidates, 25);
        assert!(policy.fingerprint.starts_with("sha256:"));
        assert!(
            IdentityResolutionPolicy::parse(
                &text.replace("retain-provider-subject", "select-first-match")
            )
            .is_err()
        );
        assert!(
            IdentityResolutionPolicy::parse(
                &text.replace("exact-case-sensitive", "case-insensitive")
            )
            .is_err()
        );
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
            "2021-02-22T15:51:45.335689Z"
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
        let text = include_str!("../../../config/v2-security-master.conf");
        let config = SecurityMasterSourceConfig::parse(text).unwrap();
        assert!(config.sec_enabled);
        assert!(config.alpaca_enabled);
        assert_eq!(config.sec_refresh_interval_hours, 24);
        assert_eq!(config.alpaca_refresh_interval_hours, 24);
        assert!(
            SecurityMasterSourceConfig::parse(&text.replace(
                SecCompanyTickerExchangeAdapter::SOURCE_URL,
                "https://example.com/redirect"
            ))
            .is_err()
        );
        assert!(
            SecurityMasterSourceConfig::parse(&text.replace(
                AlpacaAssetAdapter::SOURCE_URL,
                "https://api.alpaca.markets/v2/assets"
            ))
            .is_err()
        );
    }

    #[test]
    fn live_market_configuration_is_bounded_and_test_feed_is_fixed() {
        let config = LiveMarketConfig::parse(concat!(
            "live_market_version=1.0.0\n",
            "feed=iex\n",
            "symbols=AAPL,MSFT,SPY\n",
            "timeout_seconds=15\n",
            "max_reconnect_attempts=5\n",
        ))
        .unwrap();
        assert_eq!(config.symbols, ["AAPL", "MSFT", "SPY"]);
        assert!(config.gap_backfill_enabled);
        assert_eq!(config.gap_backfill_page_limit, 1_000);
        assert_eq!(config.gap_backfill_max_pages, 4);
        assert_eq!(config.gap_backfill_max_symbols, 5);
        assert!(config.fingerprint.starts_with("sha256:"));
        assert!(
            LiveMarketConfig::parse(concat!(
                "live_market_version=1.0.0\n",
                "feed=test\n",
                "symbols=AAPL\n",
                "timeout_seconds=15\n",
                "max_reconnect_attempts=5\n",
            ))
            .is_err()
        );
        assert!(
            LiveMarketConfig::parse(concat!(
                "live_market_version=1.0.0\n",
                "feed=test\n",
                "symbols=FAKEPACA\n",
                "timeout_seconds=15\n",
                "max_reconnect_attempts=5\n",
            ))
            .is_ok()
        );
    }

    #[test]
    fn market_frames_are_receipted_before_external_cdc_and_invalid_frames_quarantine() {
        let root = temporary_root("live-market-intake");
        let archive = LocalArchive::new(&root).unwrap();
        let ingestion = MarketDataIngestion::new(
            archive.clone(),
            AlpacaMarketDataAdapter::new("iex").unwrap(),
            Fingerprints::default(),
        );
        let outcome = ingestion
            .ingest_frame(
                br#"[{"T":"t","i":96921,"S":"AAPL","x":"D","p":126.55,"s":2,"t":"2026-12-18T15:51:44.208Z","c":["@"],"z":"C"},{"T":"q","S":"AAPL","bx":"U","bp":126.54,"bs":1,"ax":"Q","ap":126.56,"as":4,"t":"2026-12-18T15:51:45.335Z","c":["R"],"z":"C"}]"#,
                Timestamp::parse("2026-12-18T15:51:46Z").unwrap(),
                "connection001",
                1,
            )
            .unwrap();
        assert!(!outcome.quarantined);
        assert_eq!(outcome.observations.len(), 2);
        assert_eq!(outcome.canonical_event_count, 6);
        assert!(root.join("raw").exists());
        assert!(root.join("receipts").exists());
        assert!(root.join("quality").exists());
        assert!(root.join("intake-inbox").exists());
        let changes = archive.read_change_envelopes().unwrap();
        assert_eq!(changes.len(), 6);
        assert!(changes.iter().all(|change| !change.fictional));
        assert!(changes.iter().all(ChangeEnvelope::identity_is_valid));

        let invalid = ingestion
            .ingest_frame(
                br#"[{"T":"q","S":"AAPL","bx":"U","bp":127.00,"bs":1,"ax":"Q","ap":126.00,"as":1,"t":"2026-12-18T15:51:47Z","c":["R"],"z":"C"}]"#,
                Timestamp::parse("2026-12-18T15:51:48Z").unwrap(),
                "connection001",
                2,
            )
            .unwrap();
        assert!(invalid.quarantined);
        assert!(root.join("quarantine").exists());
        assert_eq!(archive.read_change_envelopes().unwrap().len(), 6);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn transport_bootstrap_is_length_prefixed_and_contains_no_endpoint_override() {
        let config = LiveMarketConfig::parse(concat!(
            "live_market_version=1.0.0\n",
            "feed=test\n",
            "symbols=FAKEPACA\n",
            "timeout_seconds=15\n",
            "max_reconnect_attempts=5\n",
        ))
        .unwrap();
        let credentials = AlpacaCredentialPair::parse_request(concat!(
            "MARKET-RADAR-ALPACA-CREDENTIALS/1\n",
            "key_id=PKTESTKEY12345678\n",
            "secret_key=TESTSECRET1234567890\n",
        ))
        .unwrap();
        let mut bytes = Vec::new();
        write_bootstrap(&mut bytes, &config, &credentials).unwrap();
        let mut cursor = 0_usize;
        let key = take_u32_field(&bytes, &mut cursor);
        let secret = take_u32_field(&bytes, &mut cursor);
        let transport = take_u32_field(&bytes, &mut cursor);
        assert_eq!(key, b"PKTESTKEY12345678");
        assert_eq!(secret, b"TESTSECRET1234567890");
        assert!(std::str::from_utf8(transport).unwrap().contains("FAKEPACA"));
        assert!(!std::str::from_utf8(transport).unwrap().contains("host"));
        assert_eq!(cursor, bytes.len());
    }

    #[test]
    fn historical_pages_share_semantic_identity_with_live_observations() {
        let adapter = AlpacaMarketDataAdapter::new("iex").unwrap();
        let received = Timestamp::parse("2026-12-18T15:51:46Z").unwrap();
        let live = adapter
            .decode_frame(
                br#"[{"T":"t","i":96921,"S":"AAPL","x":"D","p":126.55,"s":2,"t":"2026-12-18T15:51:44.208Z","c":["@"],"z":"C"}]"#,
                &received,
            )
            .unwrap();
        let historical = adapter
            .decode_historical_page(
                br#"{"symbol":"AAPL","trades":[{"i":96921,"x":"D","p":126.55,"s":2,"t":"2026-12-18T15:51:44.208Z","c":["@"],"z":"C"}],"next_page_token":null}"#,
                "trades",
                "AAPL",
                &received,
            )
            .unwrap();
        assert_eq!(live[0].observation_id, historical[0].observation_id);
        assert_ne!(live[0].raw_frame_sha256, historical[0].raw_frame_sha256);
    }

    #[test]
    fn historical_denials_are_receipted_as_quality_evidence() {
        let root = temporary_root("history-denial");
        let archive = LocalArchive::new(&root).unwrap();
        let ingestion = MarketDataIngestion::new(
            archive.clone(),
            AlpacaMarketDataAdapter::new("sip").unwrap(),
            Fingerprints::default(),
        );
        let outcome = ingestion
            .ingest_historical_page(
                "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                &HistoricalPageMetadata {
                    status_code: 403,
                    kind: "quotes".to_owned(),
                    symbol: "AAPL".to_owned(),
                    page: 1,
                    has_more: false,
                    truncated: false,
                },
                b"",
                Timestamp::parse("2026-12-18T15:51:46Z").unwrap(),
            )
            .unwrap();
        assert_eq!(outcome.status_code, 403);
        assert_eq!(outcome.canonical_event_count, 0);
        assert!(root.join("receipts").exists());
        assert!(root.join("quality").exists());
        assert!(archive.read_intake_events().unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn history_transport_metadata_is_strict_and_bounded() {
        let metadata = br#"{"schema_version":"alpaca-history-page-v1","status":200,"kind":"trades","symbol":"AAPL","page":1,"has_more":true,"truncated":true}"#;
        let body = br#"{"symbol":"AAPL","trades":[],"next_page_token":"next"}"#;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(metadata.len() as u32).to_be_bytes());
        bytes.extend_from_slice(metadata);
        bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
        bytes.extend_from_slice(body);
        let (page, restored) = read_historical_page(&mut bytes.as_slice())
            .unwrap()
            .unwrap();
        assert_eq!(page.symbol, "AAPL");
        assert!(page.truncated);
        assert_eq!(restored, body);
        assert!(read_historical_page(&mut [0, 0, 0, 0].as_slice()).is_err());
    }

    #[test]
    fn external_replay_publication_is_separate_and_semantically_deduplicated() {
        let root = temporary_root("external-replay");
        let archive = LocalArchive::new(&root).unwrap();
        let ingestion = MarketDataIngestion::new(
            archive.clone(),
            AlpacaMarketDataAdapter::new("iex").unwrap(),
            Fingerprints::default(),
        );
        let frame = br#"[{"T":"t","i":96921,"S":"AAPL","x":"D","p":126.55,"s":2,"t":"2026-12-18T15:51:44.208Z","c":["@"],"z":"C"}]"#;
        for (cursor, received) in [(1, "2026-12-18T15:51:46Z"), (2, "2026-12-18T15:51:47Z")] {
            ingestion
                .ingest_frame(
                    frame,
                    Timestamp::parse(received).unwrap(),
                    "connection001",
                    cursor,
                )
                .unwrap();
        }
        let config = LiveMarketConfig::parse(concat!(
            "live_market_version=1.0.0\n",
            "feed=iex\n",
            "symbols=AAPL\n",
            "timeout_seconds=15\n",
            "max_reconnect_attempts=5\n",
        ))
        .unwrap();
        let supervisor = LiveMarketSupervisor::new(
            archive.clone(),
            PathBuf::from("unused-stream-helper"),
            PathBuf::from("unused-history-helper"),
            Fingerprints::default(),
        );
        {
            let mut health = supervisor.health.lock().unwrap();
            health.config = Some(config);
            health.started_at_utc = Some(Timestamp::parse("2026-12-18T15:51:45Z").unwrap());
        }
        let publication = supervisor.publish_external_replay().unwrap();
        assert_eq!(publication.event_count, 2);
        assert!(archive.read_latest_replay_pack().unwrap().is_none());
        let external = archive
            .read_latest_external_entity_replay_pack(
                "alpaca-market-data",
                "listing:provider-projection:alpaca:AAPL",
                "market-observation",
            )
            .unwrap()
            .unwrap();
        assert_eq!(external.events.len(), 2);
        assert_eq!(external.events[0].receipt_ids.len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn take_u32_field<'a>(bytes: &'a [u8], cursor: &mut usize) -> &'a [u8] {
        let length = u32::from_be_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap()) as usize;
        *cursor += 4;
        let result = &bytes[*cursor..*cursor + length];
        *cursor += length;
        result
    }
}
