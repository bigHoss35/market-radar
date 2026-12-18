//! Dependency-free domain contracts for the Market Radar v2 vertical slice.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::time::{SystemTime, UNIX_EPOCH};

pub const EVENT_SCHEMA_VERSION: &str = "1.0.0";
pub const CHANGE_SCHEMA_VERSION: &str = "1.0.0";
pub const CHECKPOINT_SCHEMA_VERSION: &str = "1.0.0";
pub const TAPE_MAGIC: &[u8] = b"MARKET-RADAR-TAPE/1\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainError(pub String);

impl Display for DomainError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for DomainError {}

impl From<std::io::Error> for DomainError {
    fn from(value: std::io::Error) -> Self {
        Self(value.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(String);

impl Timestamp {
    /// Parse the deliberately narrow v1 timestamp contract and normalize it to
    /// microsecond precision. The fixed-width result sorts chronologically.
    /// Inputs with greater precision are truncated, never rounded, so a stored
    /// knowledge time cannot move later than the instant supplied by a source.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        if !value.ends_with('Z') {
            return Err(DomainError(format!("timestamp is not UTC: {value}")));
        }
        let without_z = &value[..value.len() - 1];
        let (base, fractional, has_fraction) = match without_z.split_once('.') {
            Some((base, fractional)) => (base, fractional, true),
            None => (without_z, "", false),
        };
        if base.len() != 19
            || base.as_bytes()[4] != b'-'
            || base.as_bytes()[7] != b'-'
            || base.as_bytes()[10] != b'T'
            || base.as_bytes()[13] != b':'
            || base.as_bytes()[16] != b':'
        {
            return Err(DomainError(format!(
                "invalid RFC 3339 UTC timestamp: {value}"
            )));
        }
        if !base
            .bytes()
            .enumerate()
            .filter(|(index, _)| !matches!(index, 4 | 7 | 10 | 13 | 16))
            .all(|(_, byte)| byte.is_ascii_digit())
        {
            return Err(DomainError(format!(
                "timestamp contains invalid digits: {value}"
            )));
        }
        if (has_fraction && fractional.is_empty())
            || fractional.len() > 9
            || !fractional.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(DomainError(format!(
                "timestamp precision must be zero to nine digits: {value}"
            )));
        }

        let year = parse_component(base, 0, 4, "year")?;
        let month = parse_component(base, 5, 7, "month")?;
        let day = parse_component(base, 8, 10, "day")?;
        let hour = parse_component(base, 11, 13, "hour")?;
        let minute = parse_component(base, 14, 16, "minute")?;
        let second = parse_component(base, 17, 19, "second")?;
        if year == 0
            || !(1..=12).contains(&month)
            || day == 0
            || day > days_in_month(year, month)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return Err(DomainError(format!(
                "timestamp is outside valid bounds: {value}"
            )));
        }

        let mut micros = fractional.chars().take(6).collect::<String>();
        while micros.len() < 6 {
            micros.push('0');
        }
        Ok(Self(format!("{base}.{micros}Z")))
    }

    /// Capture server-owned UTC knowledge time without relying on a locale or
    /// host time-zone database.
    pub fn now_utc() -> Result<Self, DomainError> {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| DomainError(format!("system clock predates Unix epoch: {error}")))?;
        let total_seconds = elapsed.as_secs();
        let days = i64::try_from(total_seconds / 86_400).map_err(|error| {
            DomainError(format!("system date is outside supported bounds: {error}"))
        })?;
        let second_of_day = total_seconds % 86_400;
        let (year, month, day) = civil_date_from_unix_days(days);
        let hour = second_of_day / 3_600;
        let minute = (second_of_day % 3_600) / 60;
        let second = second_of_day % 60;
        Self::parse(&format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:06}Z",
            elapsed.subsec_micros()
        ))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn date(&self) -> &str {
        &self.0[..10]
    }

    #[must_use]
    pub fn hour(&self) -> &str {
        &self.0[11..13]
    }
}

fn civil_date_from_unix_days(days: i64) -> (i64, i64, i64) {
    // Howard Hinnant's civil-from-days algorithm, with day zero at
    // 1970-01-01. It avoids locale and platform time APIs.
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

/// Convert a validated UTC calendar date to its signed day number relative to
/// the Unix epoch. Storage lifecycle code uses this instead of locale-aware
/// clocks so partition aging is deterministic on every host.
pub fn utc_date_day_number(value: &str) -> Result<i64, DomainError> {
    if value.len() != 10 {
        return Err(DomainError(format!("invalid UTC date: {value}")));
    }
    Timestamp::parse(&format!("{value}T00:00:00Z"))?;
    let year = value[0..4]
        .parse::<i64>()
        .map_err(|error| DomainError(format!("invalid UTC date year: {error}")))?;
    let month = value[5..7]
        .parse::<i64>()
        .map_err(|error| DomainError(format!("invalid UTC date month: {error}")))?;
    let day = value[8..10]
        .parse::<i64>()
        .map_err(|error| DomainError(format!("invalid UTC date day: {error}")))?;
    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Ok(era * 146_097 + day_of_era - 719_468)
}

/// Convert a signed Unix day number back to a validated UTC date. Scheduling
/// code uses this pair with `utc_date_day_number` without consulting locale or
/// host time-zone state.
pub fn utc_date_from_day_number(days: i64) -> Result<String, DomainError> {
    let (year, month, day) = civil_date_from_unix_days(days);
    let value = format!("{year:04}-{month:02}-{day:02}");
    Timestamp::parse(&format!("{value}T00:00:00Z"))?;
    Ok(value)
}

impl Display for Timestamp {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

fn parse_component(value: &str, start: usize, end: usize, label: &str) -> Result<u32, DomainError> {
    value[start..end]
        .parse::<u32>()
        .map_err(|error| DomainError(format!("invalid {label}: {error}")))
}

const fn is_leap_year(year: u32) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

const fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObservationKind {
    Trade,
    Filing,
    Broadcast,
}

impl ObservationKind {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Trade => "TradeObservation",
            Self::Filing => "FilingObservation",
            Self::Broadcast => "BroadcastObservation",
        }
    }

    #[must_use]
    pub const fn ontology_iri(self) -> &'static str {
        match self {
            Self::Trade => "https://example.org/market-radar/TradeObservation",
            Self::Filing => "https://example.org/market-radar/FilingObservation",
            Self::Broadcast => "https://example.org/market-radar/AudioObservation",
        }
    }

    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value {
            "TradeObservation" => Ok(Self::Trade),
            "FilingObservation" => Ok(Self::Filing),
            "BroadcastObservation" => Ok(Self::Broadcast),
            _ => Err(DomainError(format!(
                "unsupported observation kind: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDraft {
    pub kind: ObservationKind,
    pub subject_id: String,
    pub occurred_at_utc: Option<Timestamp>,
    pub published_at_utc: Option<Timestamp>,
    pub source_sequence: u64,
    pub source_url: String,
    pub measure: String,
    pub value: String,
}

impl EventDraft {
    #[must_use]
    pub fn identity_bytes(&self) -> Vec<u8> {
        encode_fields(&[
            self.kind.token(),
            &self.subject_id,
            self.occurred_at_utc.as_ref().map_or("", Timestamp::as_str),
            self.published_at_utc.as_ref().map_or("", Timestamp::as_str),
            &self.source_sequence.to_string(),
            &self.source_url,
            &self.measure,
            &self.value,
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fingerprints(pub BTreeMap<String, String>);

impl Fingerprints {
    pub fn insert_sha256(&mut self, name: impl Into<String>, digest: impl Into<String>) {
        let digest = digest.into();
        let value = if digest.starts_with("sha256:") {
            digest
        } else {
            format!("sha256:{digest}")
        };
        self.0.insert(name.into(), value);
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    #[must_use]
    pub fn contains_required(&self, names: &[&str]) -> bool {
        names
            .iter()
            .all(|name| self.get(name).is_some_and(is_sha256_identifier))
    }

    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut fields = Vec::with_capacity(self.0.len() * 2);
        for (name, value) in &self.0 {
            fields.push(name.as_str());
            fields.push(value.as_str());
        }
        encode_fields(&fields)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalEvent {
    pub event_id: String,
    pub kind: ObservationKind,
    pub schema_version: String,
    pub subject_id: String,
    pub source_artifact_ids: BTreeSet<String>,
    pub receipt_ids: BTreeSet<String>,
    pub occurred_at_utc: Option<Timestamp>,
    pub published_at_utc: Option<Timestamp>,
    pub first_seen_at_utc: Timestamp,
    pub received_at_utc: Timestamp,
    pub source_sequence: u64,
    pub source_url: String,
    pub measure: String,
    pub value: String,
    pub fingerprints: Fingerprints,
}

impl CanonicalEvent {
    #[must_use]
    pub fn from_draft(
        draft: EventDraft,
        source_artifact_id: String,
        receipt_id: String,
        received_at_utc: Timestamp,
        fingerprints: Fingerprints,
    ) -> Self {
        let event_id = format!("sha256:{}", sha256_hex(&draft.identity_bytes()));
        Self {
            event_id,
            kind: draft.kind,
            schema_version: EVENT_SCHEMA_VERSION.to_owned(),
            subject_id: draft.subject_id,
            source_artifact_ids: BTreeSet::from([source_artifact_id]),
            receipt_ids: BTreeSet::from([receipt_id]),
            occurred_at_utc: draft.occurred_at_utc,
            published_at_utc: draft.published_at_utc,
            first_seen_at_utc: received_at_utc.clone(),
            received_at_utc,
            source_sequence: draft.source_sequence,
            source_url: draft.source_url,
            measure: draft.measure,
            value: draft.value,
            fingerprints,
        }
    }

    pub fn merge_receipt(&mut self, other: &Self) -> Result<(), DomainError> {
        if self.event_id != other.event_id {
            return Err(DomainError(
                "cannot merge different semantic events".to_owned(),
            ));
        }
        self.source_artifact_ids
            .extend(other.source_artifact_ids.iter().cloned());
        self.receipt_ids.extend(other.receipt_ids.iter().cloned());
        if other.first_seen_at_utc < self.first_seen_at_utc {
            self.first_seen_at_utc = other.first_seen_at_utc.clone();
            self.received_at_utc = other.received_at_utc.clone();
        }
        Ok(())
    }

    #[must_use]
    pub fn ordering_key(&self) -> (&Timestamp, u64, &str) {
        (
            &self.first_seen_at_utc,
            self.source_sequence,
            &self.event_id,
        )
    }

    #[must_use]
    pub fn to_record(&self) -> Vec<u8> {
        let artifacts = self
            .source_artifact_ids
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        let receipts = self
            .receipt_ids
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        let fingerprint_bytes = self.fingerprints.canonical_bytes();
        let fingerprint_hex = hex_encode(&fingerprint_bytes);
        encode_fields(&[
            &self.event_id,
            self.kind.token(),
            &self.schema_version,
            &self.subject_id,
            &artifacts,
            &receipts,
            self.occurred_at_utc.as_ref().map_or("", Timestamp::as_str),
            self.published_at_utc.as_ref().map_or("", Timestamp::as_str),
            self.first_seen_at_utc.as_str(),
            self.received_at_utc.as_str(),
            &self.source_sequence.to_string(),
            &self.source_url,
            &self.measure,
            &self.value,
            &fingerprint_hex,
        ])
    }

    pub fn from_record(bytes: &[u8]) -> Result<Self, DomainError> {
        let fields = decode_fields(bytes, 15)?;
        let fingerprint_bytes = hex_decode(&fields[14])?;
        let fingerprint_fields = decode_fields(&fingerprint_bytes, usize::MAX)?;
        if !fingerprint_fields.len().is_multiple_of(2) {
            return Err(DomainError("invalid fingerprint field pairs".to_owned()));
        }
        let mut fingerprints = Fingerprints::default();
        let (pairs, remainder) = fingerprint_fields.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err(DomainError("invalid fingerprint field pairs".to_owned()));
        }
        for pair in pairs {
            fingerprints.0.insert(pair[0].clone(), pair[1].clone());
        }
        let event = Self {
            event_id: fields[0].clone(),
            kind: ObservationKind::parse(&fields[1])?,
            schema_version: fields[2].clone(),
            subject_id: fields[3].clone(),
            source_artifact_ids: split_set(&fields[4]),
            receipt_ids: split_set(&fields[5]),
            occurred_at_utc: parse_optional_timestamp(&fields[6])?,
            published_at_utc: parse_optional_timestamp(&fields[7])?,
            first_seen_at_utc: Timestamp::parse(&fields[8])?,
            received_at_utc: Timestamp::parse(&fields[9])?,
            source_sequence: fields[10]
                .parse::<u64>()
                .map_err(|error| DomainError(format!("invalid source sequence: {error}")))?,
            source_url: fields[11].clone(),
            measure: fields[12].clone(),
            value: fields[13].clone(),
            fingerprints,
        };
        let identity = EventDraft {
            kind: event.kind,
            subject_id: event.subject_id.clone(),
            occurred_at_utc: event.occurred_at_utc.clone(),
            published_at_utc: event.published_at_utc.clone(),
            source_sequence: event.source_sequence,
            source_url: event.source_url.clone(),
            measure: event.measure.clone(),
            value: event.value.clone(),
        };
        let expected = format!("sha256:{}", sha256_hex(&identity.identity_bytes()));
        let legacy_expected = legacy_millisecond_event_identity(&identity);
        if event.event_id != expected && event.event_id != legacy_expected {
            return Err(DomainError(
                "event identity does not match content".to_owned(),
            ));
        }
        Ok(event)
    }
}

fn legacy_millisecond_event_identity(draft: &EventDraft) -> String {
    let occurred = draft
        .occurred_at_utc
        .as_ref()
        .map_or_else(String::new, legacy_millisecond_timestamp);
    let published = draft
        .published_at_utc
        .as_ref()
        .map_or_else(String::new, legacy_millisecond_timestamp);
    format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            draft.kind.token(),
            &draft.subject_id,
            &occurred,
            &published,
            &draft.source_sequence.to_string(),
            &draft.source_url,
            &draft.measure,
            &draft.value,
        ]))
    )
}

fn legacy_millisecond_timestamp(value: &Timestamp) -> String {
    format!("{}.{}Z", &value.as_str()[..19], &value.as_str()[20..23])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeOperation {
    Snapshot,
    Create,
    Update,
    Correction,
    Retraction,
    Delete,
}

impl ChangeOperation {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Snapshot => "snapshot",
            Self::Create => "create",
            Self::Update => "update",
            Self::Correction => "correction",
            Self::Retraction => "retraction",
            Self::Delete => "delete",
        }
    }

    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value {
            "snapshot" => Ok(Self::Snapshot),
            "create" => Ok(Self::Create),
            "update" => Ok(Self::Update),
            "correction" => Ok(Self::Correction),
            "retraction" => Ok(Self::Retraction),
            "delete" => Ok(Self::Delete),
            _ => Err(DomainError(format!(
                "unsupported change operation: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeEnvelope {
    pub change_id: String,
    pub schema_version: String,
    pub operation: ChangeOperation,
    pub connector_id: String,
    pub source_id: String,
    pub source_cursor: u64,
    pub subject_id: String,
    pub field: String,
    pub before_event_id: Option<String>,
    pub after_event_id: String,
    pub source_event_at_utc: Option<Timestamp>,
    pub received_at_utc: Timestamp,
    pub committed_at_utc: Timestamp,
    pub receipt_id: String,
    pub raw_sha256: String,
    pub fingerprints: Fingerprints,
    pub fictional: bool,
}

impl ChangeEnvelope {
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        operation: ChangeOperation,
        connector_id: String,
        source_id: String,
        source_cursor: u64,
        subject_id: String,
        field: String,
        before_event_id: Option<String>,
        after_event_id: String,
        source_event_at_utc: Option<Timestamp>,
        received_at_utc: Timestamp,
        committed_at_utc: Timestamp,
        receipt_id: String,
        raw_sha256: String,
        fingerprints: Fingerprints,
    ) -> Self {
        Self::new_with_fictional(
            operation,
            connector_id,
            source_id,
            source_cursor,
            subject_id,
            field,
            before_event_id,
            after_event_id,
            source_event_at_utc,
            received_at_utc,
            committed_at_utc,
            receipt_id,
            raw_sha256,
            fingerprints,
            true,
        )
    }

    /// Construct a change envelope for an actual external provider
    /// observation. It uses the same identity contract as fictional CDC while
    /// keeping the evidence classification explicit in the stored record.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new_external(
        operation: ChangeOperation,
        connector_id: String,
        source_id: String,
        source_cursor: u64,
        subject_id: String,
        field: String,
        before_event_id: Option<String>,
        after_event_id: String,
        source_event_at_utc: Option<Timestamp>,
        received_at_utc: Timestamp,
        committed_at_utc: Timestamp,
        receipt_id: String,
        raw_sha256: String,
        fingerprints: Fingerprints,
    ) -> Self {
        Self::new_with_fictional(
            operation,
            connector_id,
            source_id,
            source_cursor,
            subject_id,
            field,
            before_event_id,
            after_event_id,
            source_event_at_utc,
            received_at_utc,
            committed_at_utc,
            receipt_id,
            raw_sha256,
            fingerprints,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_fictional(
        operation: ChangeOperation,
        connector_id: String,
        source_id: String,
        source_cursor: u64,
        subject_id: String,
        field: String,
        before_event_id: Option<String>,
        after_event_id: String,
        source_event_at_utc: Option<Timestamp>,
        received_at_utc: Timestamp,
        committed_at_utc: Timestamp,
        receipt_id: String,
        raw_sha256: String,
        fingerprints: Fingerprints,
        fictional: bool,
    ) -> Self {
        let change_id = change_identity(
            operation,
            &connector_id,
            &source_id,
            source_cursor,
            &subject_id,
            &field,
            before_event_id.as_deref(),
            &after_event_id,
        );
        Self {
            change_id,
            schema_version: CHANGE_SCHEMA_VERSION.to_owned(),
            operation,
            connector_id,
            source_id,
            source_cursor,
            subject_id,
            field,
            before_event_id,
            after_event_id,
            source_event_at_utc,
            received_at_utc,
            committed_at_utc,
            receipt_id,
            raw_sha256,
            fingerprints,
            fictional,
        }
    }

    #[must_use]
    pub fn identity_is_valid(&self) -> bool {
        self.schema_version == CHANGE_SCHEMA_VERSION
            && self.change_id
                == change_identity(
                    self.operation,
                    &self.connector_id,
                    &self.source_id,
                    self.source_cursor,
                    &self.subject_id,
                    &self.field,
                    self.before_event_id.as_deref(),
                    &self.after_event_id,
                )
    }

    #[must_use]
    pub fn to_record(&self) -> Vec<u8> {
        let fingerprint_hex = hex_encode(&self.fingerprints.canonical_bytes());
        encode_fields(&[
            &self.change_id,
            &self.schema_version,
            self.operation.token(),
            &self.connector_id,
            &self.source_id,
            &self.source_cursor.to_string(),
            &self.subject_id,
            &self.field,
            self.before_event_id.as_deref().unwrap_or_default(),
            &self.after_event_id,
            self.source_event_at_utc
                .as_ref()
                .map_or("", Timestamp::as_str),
            self.received_at_utc.as_str(),
            self.committed_at_utc.as_str(),
            &self.receipt_id,
            &self.raw_sha256,
            &fingerprint_hex,
            if self.fictional { "true" } else { "false" },
        ])
    }

    pub fn from_record(bytes: &[u8]) -> Result<Self, DomainError> {
        let fields = decode_fields(bytes, 17)?;
        let envelope = Self {
            change_id: fields[0].clone(),
            schema_version: fields[1].clone(),
            operation: ChangeOperation::parse(&fields[2])?,
            connector_id: fields[3].clone(),
            source_id: fields[4].clone(),
            source_cursor: fields[5]
                .parse::<u64>()
                .map_err(|error| DomainError(format!("invalid source cursor: {error}")))?,
            subject_id: fields[6].clone(),
            field: fields[7].clone(),
            before_event_id: (!fields[8].is_empty()).then(|| fields[8].clone()),
            after_event_id: fields[9].clone(),
            source_event_at_utc: parse_optional_timestamp(&fields[10])?,
            received_at_utc: Timestamp::parse(&fields[11])?,
            committed_at_utc: Timestamp::parse(&fields[12])?,
            receipt_id: fields[13].clone(),
            raw_sha256: fields[14].clone(),
            fingerprints: decode_fingerprints(&fields[15])?,
            fictional: match fields[16].as_str() {
                "true" => true,
                "false" => false,
                value => return Err(DomainError(format!("invalid fictional flag: {value}"))),
            },
        };
        if !envelope.identity_is_valid() {
            return Err(DomainError(
                "change identity does not match content or safety contract".to_owned(),
            ));
        }
        Ok(envelope)
    }
}

#[allow(clippy::too_many_arguments)]
fn change_identity(
    operation: ChangeOperation,
    connector_id: &str,
    source_id: &str,
    source_cursor: u64,
    subject_id: &str,
    field: &str,
    before_event_id: Option<&str>,
    after_event_id: &str,
) -> String {
    format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            CHANGE_SCHEMA_VERSION,
            operation.token(),
            connector_id,
            source_id,
            &source_cursor.to_string(),
            subject_id,
            field,
            before_event_id.unwrap_or_default(),
            after_event_id,
        ]))
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCheckpoint {
    pub checkpoint_id: String,
    pub schema_version: String,
    pub connector_id: String,
    pub source_id: String,
    pub source_cursor: u64,
    pub committed_at_utc: Timestamp,
    pub last_change_id: String,
    pub configuration_fingerprint: String,
    pub fictional: bool,
}

impl SourceCheckpoint {
    #[must_use]
    pub fn new(
        connector_id: String,
        source_id: String,
        source_cursor: u64,
        committed_at_utc: Timestamp,
        last_change_id: String,
        configuration_fingerprint: String,
    ) -> Self {
        let checkpoint_id = checkpoint_identity(
            &connector_id,
            &source_id,
            source_cursor,
            &committed_at_utc,
            &last_change_id,
            &configuration_fingerprint,
        );
        Self {
            checkpoint_id,
            schema_version: CHECKPOINT_SCHEMA_VERSION.to_owned(),
            connector_id,
            source_id,
            source_cursor,
            committed_at_utc,
            last_change_id,
            configuration_fingerprint,
            fictional: true,
        }
    }

    #[must_use]
    pub fn identity_is_valid(&self) -> bool {
        let current = checkpoint_identity(
            &self.connector_id,
            &self.source_id,
            self.source_cursor,
            &self.committed_at_utc,
            &self.last_change_id,
            &self.configuration_fingerprint,
        );
        let legacy = checkpoint_identity_with_timestamp(
            &self.connector_id,
            &self.source_id,
            self.source_cursor,
            &legacy_millisecond_timestamp(&self.committed_at_utc),
            &self.last_change_id,
            &self.configuration_fingerprint,
        );
        self.schema_version == CHECKPOINT_SCHEMA_VERSION
            && self.fictional
            && is_sha256_identifier(&self.last_change_id)
            && is_sha256_identifier(&self.configuration_fingerprint)
            && (self.checkpoint_id == current || self.checkpoint_id == legacy)
    }

    #[must_use]
    pub fn to_record(&self) -> Vec<u8> {
        encode_fields(&[
            &self.checkpoint_id,
            &self.schema_version,
            &self.connector_id,
            &self.source_id,
            &self.source_cursor.to_string(),
            self.committed_at_utc.as_str(),
            &self.last_change_id,
            &self.configuration_fingerprint,
            if self.fictional { "true" } else { "false" },
        ])
    }

    pub fn from_record(bytes: &[u8]) -> Result<Self, DomainError> {
        let fields = decode_fields(bytes, 9)?;
        let checkpoint = Self {
            checkpoint_id: fields[0].clone(),
            schema_version: fields[1].clone(),
            connector_id: fields[2].clone(),
            source_id: fields[3].clone(),
            source_cursor: fields[4]
                .parse::<u64>()
                .map_err(|error| DomainError(format!("invalid checkpoint cursor: {error}")))?,
            committed_at_utc: Timestamp::parse(&fields[5])?,
            last_change_id: fields[6].clone(),
            configuration_fingerprint: fields[7].clone(),
            fictional: match fields[8].as_str() {
                "true" => true,
                "false" => false,
                value => return Err(DomainError(format!("invalid fictional flag: {value}"))),
            },
        };
        if !checkpoint.identity_is_valid() {
            return Err(DomainError(
                "checkpoint identity does not match content or safety contract".to_owned(),
            ));
        }
        Ok(checkpoint)
    }
}

fn checkpoint_identity(
    connector_id: &str,
    source_id: &str,
    source_cursor: u64,
    committed_at_utc: &Timestamp,
    last_change_id: &str,
    configuration_fingerprint: &str,
) -> String {
    checkpoint_identity_with_timestamp(
        connector_id,
        source_id,
        source_cursor,
        committed_at_utc.as_str(),
        last_change_id,
        configuration_fingerprint,
    )
}

fn checkpoint_identity_with_timestamp(
    connector_id: &str,
    source_id: &str,
    source_cursor: u64,
    committed_at_utc: &str,
    last_change_id: &str,
    configuration_fingerprint: &str,
) -> String {
    format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            CHECKPOINT_SCHEMA_VERSION,
            connector_id,
            source_id,
            &source_cursor.to_string(),
            committed_at_utc,
            last_change_id,
            configuration_fingerprint,
        ]))
    )
}

fn decode_fingerprints(value: &str) -> Result<Fingerprints, DomainError> {
    let bytes = hex_decode(value)?;
    let fields = decode_fields(&bytes, usize::MAX)?;
    if !fields.len().is_multiple_of(2) {
        return Err(DomainError("invalid fingerprint field pairs".to_owned()));
    }
    let mut fingerprints = Fingerprints::default();
    for pair in fields.as_chunks::<2>().0 {
        fingerprints.0.insert(pair[0].clone(), pair[1].clone());
    }
    Ok(fingerprints)
}

fn split_set(value: &str) -> BTreeSet<String> {
    if value.is_empty() {
        BTreeSet::new()
    } else {
        value.split(',').map(ToOwned::to_owned).collect()
    }
}

fn parse_optional_timestamp(value: &str) -> Result<Option<Timestamp>, DomainError> {
    if value.is_empty() {
        Ok(None)
    } else {
        Timestamp::parse(value).map(Some)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StateAtom {
    MarketObserved,
    FilingEvidenceAvailable,
    AttentionObserved,
}

impl StateAtom {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::MarketObserved => "market-observed",
            Self::FilingEvidenceAvailable => "filing-evidence-available",
            Self::AttentionObserved => "attention-observed",
        }
    }

    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value {
            "market-observed" => Ok(Self::MarketObserved),
            "filing-evidence-available" => Ok(Self::FilingEvidenceAvailable),
            "attention-observed" => Ok(Self::AttentionObserved),
            _ => Err(DomainError(format!(
                "unsupported semantic state atom: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateTransition {
    pub transition_id: String,
    pub subject_id: String,
    pub prior: BTreeSet<StateAtom>,
    pub resulting: BTreeSet<StateAtom>,
    pub asserted_atom: StateAtom,
    pub evidence_event_id: String,
    pub transitioned_at_utc: Timestamp,
    pub fingerprints: Fingerprints,
}

impl StateTransition {
    #[must_use]
    pub fn new(
        subject_id: String,
        prior: BTreeSet<StateAtom>,
        asserted_atom: StateAtom,
        evidence_event_id: String,
        transitioned_at_utc: Timestamp,
        fingerprints: Fingerprints,
    ) -> Self {
        let mut resulting = prior.clone();
        resulting.insert(asserted_atom);
        let identity = transition_identity_bytes(
            &subject_id,
            &prior,
            &resulting,
            asserted_atom,
            &evidence_event_id,
            &transitioned_at_utc,
            &fingerprints,
        );
        Self {
            transition_id: format!("sha256:{}", sha256_hex(&identity)),
            subject_id,
            prior,
            resulting,
            asserted_atom,
            evidence_event_id,
            transitioned_at_utc,
            fingerprints,
        }
    }

    #[must_use]
    pub fn identity_is_valid(&self) -> bool {
        let identity = transition_identity_bytes(
            &self.subject_id,
            &self.prior,
            &self.resulting,
            self.asserted_atom,
            &self.evidence_event_id,
            &self.transitioned_at_utc,
            &self.fingerprints,
        );
        self.transition_id == format!("sha256:{}", sha256_hex(&identity))
    }
}

fn transition_identity_bytes(
    subject_id: &str,
    prior: &BTreeSet<StateAtom>,
    resulting: &BTreeSet<StateAtom>,
    asserted_atom: StateAtom,
    evidence_event_id: &str,
    transitioned_at_utc: &Timestamp,
    fingerprints: &Fingerprints,
) -> Vec<u8> {
    let prior = state_tokens(prior);
    let resulting = state_tokens(resulting);
    let fingerprint_hex = hex_encode(&fingerprints.canonical_bytes());
    encode_fields(&[
        subject_id,
        &prior,
        &resulting,
        asserted_atom.token(),
        evidence_event_id,
        transitioned_at_utc.as_str(),
        &fingerprint_hex,
    ])
}

#[must_use]
pub fn state_tokens(states: &BTreeSet<StateAtom>) -> String {
    states
        .iter()
        .map(|state| state.token())
        .collect::<Vec<_>>()
        .join("+")
}

#[must_use]
pub fn state_fingerprint(subject_id: &str, states: &BTreeSet<StateAtom>) -> String {
    format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[subject_id, &state_tokens(states)]))
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Fail,
}

impl CheckStatus {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityCheck {
    pub control_id: String,
    pub status: CheckStatus,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityReport {
    pub report_id: String,
    pub receipt_id: String,
    pub checks: Vec<QualityCheck>,
}

impl QualityReport {
    #[must_use]
    pub fn new(receipt_id: String, checks: Vec<QualityCheck>) -> Self {
        let mut fields = vec![receipt_id.as_str()];
        for check in &checks {
            fields.extend([
                check.control_id.as_str(),
                check.status.token(),
                check.message.as_str(),
            ]);
        }
        let report_id = format!("sha256:{}", sha256_hex(&encode_fields(&fields)));
        Self {
            report_id,
            receipt_id,
            checks,
        }
    }

    #[must_use]
    pub fn conforms(&self) -> bool {
        self.checks
            .iter()
            .all(|check| check.status == CheckStatus::Pass)
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let checks = self
            .checks
            .iter()
            .map(|check| {
                format!(
                    "{{\"control_id\":\"{}\",\"status\":\"{}\",\"message\":\"{}\"}}",
                    json_escape(&check.control_id),
                    check.status.token(),
                    json_escape(&check.message)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"report_id\":\"{}\",\"receipt_id\":\"{}\",\"conforms\":{},\"checks\":[{}]}}\n",
            self.report_id,
            self.receipt_id,
            self.conforms(),
            checks
        )
    }
}

#[must_use]
pub fn is_sha256_identifier(value: &str) -> bool {
    value.len() == 71
        && value.starts_with("sha256:")
        && value[7..]
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

#[must_use]
pub fn encode_fields(fields: &[&str]) -> Vec<u8> {
    let mut output = Vec::new();
    for field in fields {
        output.extend_from_slice(field.len().to_string().as_bytes());
        output.push(b':');
        output.extend_from_slice(field.as_bytes());
    }
    output
}

pub fn decode_fields(bytes: &[u8], expected: usize) -> Result<Vec<String>, DomainError> {
    let mut fields = Vec::new();
    let mut cursor = 0;
    while cursor < bytes.len() {
        let colon = bytes[cursor..]
            .iter()
            .position(|byte| *byte == b':')
            .ok_or_else(|| DomainError("missing field length delimiter".to_owned()))?
            + cursor;
        let length_text = std::str::from_utf8(&bytes[cursor..colon])
            .map_err(|error| DomainError(format!("invalid field length: {error}")))?;
        let length = length_text
            .parse::<usize>()
            .map_err(|error| DomainError(format!("invalid field length: {error}")))?;
        let start = colon + 1;
        let end = start
            .checked_add(length)
            .ok_or_else(|| DomainError("field length overflow".to_owned()))?;
        if end > bytes.len() {
            return Err(DomainError("field extends beyond record".to_owned()));
        }
        fields.push(
            std::str::from_utf8(&bytes[start..end])
                .map_err(|error| DomainError(format!("field is not UTF-8: {error}")))?
                .to_owned(),
        );
        cursor = end;
    }
    if expected != usize::MAX && fields.len() != expected {
        return Err(DomainError(format!(
            "expected {expected} fields, found {}",
            fields.len()
        )));
    }
    Ok(fields)
}

#[must_use]
pub fn json_escape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character.is_control() => {
                output.push_str(&format!("\\u{:04x}", u32::from(character)));
            }
            character => output.push(character),
        }
    }
    output
}

#[must_use]
pub fn sha256_hex(input: &[u8]) -> String {
    let mut state = [
        0x6a09_e667_u32,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_length = (input.len() as u64).wrapping_mul(8);
    let mut padded = input.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_length.to_be_bytes());

    let (chunks, remainder) = padded.as_chunks::<64>();
    debug_assert!(remainder.is_empty());
    for chunk in chunks {
        let mut schedule = [0_u32; 64];
        for (index, bytes) in chunk.as_chunks::<4>().0.iter().enumerate() {
            schedule[index] = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for index in 16..64 {
            let s0 = schedule[index - 15].rotate_right(7)
                ^ schedule[index - 15].rotate_right(18)
                ^ (schedule[index - 15] >> 3);
            let s1 = schedule[index - 2].rotate_right(17)
                ^ schedule[index - 2].rotate_right(19)
                ^ (schedule[index - 2] >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }

        let mut working = state;
        for index in 0..64 {
            let sum1 = working[4].rotate_right(6)
                ^ working[4].rotate_right(11)
                ^ working[4].rotate_right(25);
            let choose = (working[4] & working[5]) ^ ((!working[4]) & working[6]);
            let temp1 = working[7]
                .wrapping_add(sum1)
                .wrapping_add(choose)
                .wrapping_add(SHA256_CONSTANTS[index])
                .wrapping_add(schedule[index]);
            let sum0 = working[0].rotate_right(2)
                ^ working[0].rotate_right(13)
                ^ working[0].rotate_right(22);
            let majority =
                (working[0] & working[1]) ^ (working[0] & working[2]) ^ (working[1] & working[2]);
            let temp2 = sum0.wrapping_add(majority);
            working = [
                temp1.wrapping_add(temp2),
                working[0],
                working[1],
                working[2],
                working[3].wrapping_add(temp1),
                working[4],
                working[5],
                working[6],
            ];
        }
        for (slot, value) in state.iter_mut().zip(working) {
            *slot = slot.wrapping_add(value);
        }
    }

    state.iter().map(|word| format!("{word:08x}")).collect()
}

const SHA256_CONSTANTS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

#[must_use]
pub fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn hex_decode(value: &str) -> Result<Vec<u8>, DomainError> {
    if !value.len().is_multiple_of(2) || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DomainError("invalid hexadecimal value".to_owned()));
    }
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let text = std::str::from_utf8(pair)
                .map_err(|error| DomainError(format!("invalid hexadecimal value: {error}")))?;
            u8::from_str_radix(text, 16)
                .map_err(|error| DomainError(format!("invalid hexadecimal value: {error}")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn timestamps_normalize_and_sort() {
        let first = Timestamp::parse("2026-12-16T14:30:01Z").unwrap();
        let second = Timestamp::parse("2026-12-16T14:30:01.010Z").unwrap();
        let precise = Timestamp::parse("2026-12-16T14:30:01.010234987Z").unwrap();
        assert_eq!(first.as_str(), "2026-12-16T14:30:01.000000Z");
        assert_eq!(second.as_str(), "2026-12-16T14:30:01.010000Z");
        assert_eq!(precise.as_str(), "2026-12-16T14:30:01.010234Z");
        assert!(first < second);
        assert!(Timestamp::parse("2026-12-16T14:30:01.Z").is_err());
        assert!(Timestamp::parse("2026-02-29T00:00:00Z").is_err());
    }

    #[test]
    fn server_time_conversion_handles_epoch_and_leap_boundaries() {
        assert_eq!(civil_date_from_unix_days(0), (1970, 1, 1));
        assert_eq!(civil_date_from_unix_days(19_782), (2024, 2, 29));
        assert_eq!(civil_date_from_unix_days(20_438), (2025, 12, 16));
        assert_eq!(utc_date_day_number("1970-01-01").unwrap(), 0);
        assert_eq!(utc_date_from_day_number(0).unwrap(), "1970-01-01");
        assert_eq!(utc_date_from_day_number(19_782).unwrap(), "2024-02-29");
        assert_eq!(utc_date_day_number("2024-02-29").unwrap(), 19_782);
        assert_eq!(utc_date_day_number("2025-12-16").unwrap(), 20_438);
        assert!(utc_date_day_number("2025-02-29").is_err());
        assert!(Timestamp::now_utc().unwrap().as_str().ends_with('Z'));
    }

    #[test]
    fn field_encoding_round_trips_control_characters() {
        let encoded = encode_fields(&["alpha", "contains\nnewline", ""]);
        assert_eq!(
            decode_fields(&encoded, 3).unwrap(),
            vec!["alpha", "contains\nnewline", ""]
        );
    }

    #[test]
    fn event_record_round_trips_and_detects_tampering() {
        let draft = EventDraft {
            kind: ObservationKind::Trade,
            subject_id: "issuer:ASTER".to_owned(),
            occurred_at_utc: Some(Timestamp::parse("2026-12-16T14:30:00Z").unwrap()),
            published_at_utc: None,
            source_sequence: 1,
            source_url: "https://feed.example.invalid/trade".to_owned(),
            measure: "last_price_usd".to_owned(),
            value: "10.00".to_owned(),
        };
        let mut fingerprints = Fingerprints::default();
        fingerprints.insert_sha256("schema", sha256_hex(b"schema"));
        let event = CanonicalEvent::from_draft(
            draft,
            format!("sha256:{}", sha256_hex(b"raw")),
            format!("sha256:{}", sha256_hex(b"receipt")),
            Timestamp::parse("2026-12-16T14:30:01Z").unwrap(),
            fingerprints,
        );
        let encoded = event.to_record();
        assert_eq!(CanonicalEvent::from_record(&encoded).unwrap(), event);
        let mut tampered = encoded;
        let value_offset = tampered
            .windows(b"10.00".len())
            .position(|window| window == b"10.00")
            .unwrap();
        tampered[value_offset] = b'9';
        assert!(CanonicalEvent::from_record(&tampered).is_err());
    }

    #[test]
    fn legacy_millisecond_event_identity_survives_microsecond_normalization() {
        let draft = EventDraft {
            kind: ObservationKind::Trade,
            subject_id: "issuer:LEGACY".to_owned(),
            occurred_at_utc: Some(Timestamp::parse("2026-12-16T14:30:00.123Z").unwrap()),
            published_at_utc: None,
            source_sequence: 7,
            source_url: "https://feed.example.invalid/legacy".to_owned(),
            measure: "last_price_usd".to_owned(),
            value: "10.00".to_owned(),
        };
        let legacy_id = legacy_millisecond_event_identity(&draft);
        let mut event = CanonicalEvent::from_draft(
            draft,
            format!("sha256:{}", sha256_hex(b"legacy-raw")),
            format!("sha256:{}", sha256_hex(b"legacy-receipt")),
            Timestamp::parse("2026-12-16T14:30:01.456Z").unwrap(),
            Fingerprints::default(),
        );
        event.event_id = legacy_id;
        assert_eq!(
            CanonicalEvent::from_record(&event.to_record())
                .unwrap()
                .event_id,
            event.event_id
        );
    }

    #[test]
    fn change_and_checkpoint_records_are_self_validating() {
        let mut fingerprints = Fingerprints::default();
        fingerprints.insert_sha256("configuration", sha256_hex(b"configuration"));
        let received = Timestamp::parse("2026-12-16T14:30:01Z").unwrap();
        let committed = Timestamp::parse("2026-12-16T14:30:01.010Z").unwrap();
        let after_event_id = format!("sha256:{}", sha256_hex(b"event"));
        let envelope = ChangeEnvelope::new(
            ChangeOperation::Create,
            "fictional-stream".to_owned(),
            "fictional-market".to_owned(),
            1,
            "issuer:ASTER".to_owned(),
            "last_price_usd".to_owned(),
            None,
            after_event_id,
            Some(Timestamp::parse("2026-12-16T14:30:00Z").unwrap()),
            received,
            committed.clone(),
            format!("sha256:{}", sha256_hex(b"receipt")),
            sha256_hex(b"raw"),
            fingerprints,
        );
        assert_eq!(
            ChangeEnvelope::from_record(&envelope.to_record()).unwrap(),
            envelope
        );
        let checkpoint = SourceCheckpoint::new(
            envelope.connector_id.clone(),
            envelope.source_id.clone(),
            envelope.source_cursor,
            committed,
            envelope.change_id,
            format!("sha256:{}", sha256_hex(b"configuration")),
        );
        assert_eq!(
            SourceCheckpoint::from_record(&checkpoint.to_record()).unwrap(),
            checkpoint
        );
        let mut legacy_checkpoint = checkpoint.clone();
        legacy_checkpoint.checkpoint_id = checkpoint_identity_with_timestamp(
            &legacy_checkpoint.connector_id,
            &legacy_checkpoint.source_id,
            legacy_checkpoint.source_cursor,
            &legacy_millisecond_timestamp(&legacy_checkpoint.committed_at_utc),
            &legacy_checkpoint.last_change_id,
            &legacy_checkpoint.configuration_fingerprint,
        );
        assert!(
            SourceCheckpoint::from_record(&legacy_checkpoint.to_record()).is_ok(),
            "legacy millisecond checkpoint IDs must survive timestamp normalization"
        );
    }
}
