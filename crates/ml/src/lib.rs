//! Point-in-time materialization of sealed external observations into private,
//! compressed feature and label products. This crate does not train a model or
//! route a prediction to an action.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use market_radar_archive::{CompressedArtifact, LocalArchive, ObjectStore, ReplayPack};
use market_radar_connectors::{
    IdentityResolutionPolicy, IdentityResolutionStatus, SecurityMasterSnapshot,
    resolve_symbol_across_snapshots,
};
use market_radar_domain::{
    CanonicalEvent, DomainError, Timestamp, encode_fields, json_escape, sha256_hex,
};

const FEATURE_NAMES: [&str; 8] = [
    "midpoint_return_1_basis_points",
    "midpoint_return_3_basis_points",
    "moving_mean_gap_basis_points",
    "mean_absolute_move_basis_points",
    "spread_basis_points",
    "quote_size_imbalance",
    "trade_size_gap_basis_points",
    "trade_price_to_mid_basis_points",
];

const EXPECTED_CONFIG_KEYS: [&str; 16] = [
    "factory_version",
    "provider_id",
    "feature_set_version",
    "label_definition_version",
    "lookback_points",
    "horizon_points",
    "minimum_complete_points_per_listing",
    "maximum_rows_per_run",
    "maximum_spread_basis_points",
    "require_resolved_identity",
    "require_uncrossed_quote",
    "redistribution_scope",
    "output_compression",
    "automatic_model_training_permitted",
    "prediction_to_action_permitted",
    "broker_routing_permitted",
];

#[derive(Debug, Clone, PartialEq)]
pub struct MlDataFactoryConfig {
    pub factory_version: String,
    pub provider_id: String,
    pub feature_set_version: String,
    pub label_definition_version: String,
    pub lookback_points: usize,
    pub horizon_points: usize,
    pub minimum_complete_points_per_listing: usize,
    pub maximum_rows_per_run: usize,
    pub maximum_spread_basis_points: f64,
    pub fingerprint: String,
}

impl MlDataFactoryConfig {
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let mut values = BTreeMap::<String, String>::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                DomainError(format!(
                    "ML data factory config line {} lacks '='",
                    index + 1
                ))
            })?;
            if key.is_empty() || value.is_empty() {
                return Err(DomainError(format!(
                    "ML data factory config line {} has an empty key or value",
                    index + 1
                )));
            }
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!(
                    "duplicate ML data factory config key: {key}"
                )));
            }
        }
        let expected = EXPECTED_CONFIG_KEYS.into_iter().collect::<BTreeSet<_>>();
        let actual = values.keys().map(String::as_str).collect::<BTreeSet<_>>();
        let missing = expected.difference(&actual).copied().collect::<Vec<_>>();
        let unknown = actual.difference(&expected).copied().collect::<Vec<_>>();
        if !missing.is_empty() || !unknown.is_empty() {
            return Err(DomainError(format!(
                "ML data factory config keys differ; missing={missing:?} unknown={unknown:?}"
            )));
        }
        for key in ["require_resolved_identity", "require_uncrossed_quote"] {
            if required(&values, key)? != "true" {
                return Err(DomainError(format!("{key} must remain true")));
            }
        }
        for key in [
            "automatic_model_training_permitted",
            "prediction_to_action_permitted",
            "broker_routing_permitted",
        ] {
            if required(&values, key)? != "false" {
                return Err(DomainError(format!("{key} must remain false")));
            }
        }
        if required(&values, "redistribution_scope")? != "private-local-only" {
            return Err(DomainError(
                "redistribution_scope must remain private-local-only".to_owned(),
            ));
        }
        if required(&values, "output_compression")? != "mrlzss-v1" {
            return Err(DomainError(
                "output_compression must remain mrlzss-v1".to_owned(),
            ));
        }
        let config = Self {
            factory_version: bounded_token(required(&values, "factory_version")?, 32)?,
            provider_id: bounded_token(required(&values, "provider_id")?, 128)?,
            feature_set_version: bounded_token(required(&values, "feature_set_version")?, 128)?,
            label_definition_version: bounded_token(
                required(&values, "label_definition_version")?,
                128,
            )?,
            lookback_points: positive_usize(&values, "lookback_points")?,
            horizon_points: positive_usize(&values, "horizon_points")?,
            minimum_complete_points_per_listing: positive_usize(
                &values,
                "minimum_complete_points_per_listing",
            )?,
            maximum_rows_per_run: positive_usize(&values, "maximum_rows_per_run")?,
            maximum_spread_basis_points: required(&values, "maximum_spread_basis_points")?
                .parse::<f64>()
                .map_err(|error| DomainError(format!("maximum spread is invalid: {error}")))?,
            fingerprint: format!("sha256:{}", sha256_hex(text.as_bytes())),
        };
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), DomainError> {
        if !(5..=240).contains(&self.lookback_points) {
            return Err(DomainError(
                "lookback_points must be between 5 and 240".to_owned(),
            ));
        }
        if !(1..=120).contains(&self.horizon_points) {
            return Err(DomainError(
                "horizon_points must be between 1 and 120".to_owned(),
            ));
        }
        let minimum = self.lookback_points + self.horizon_points + 1;
        if self.minimum_complete_points_per_listing < minimum {
            return Err(DomainError(format!(
                "minimum_complete_points_per_listing must be at least {minimum}"
            )));
        }
        if !(100..=5_000_000).contains(&self.maximum_rows_per_run) {
            return Err(DomainError(
                "maximum_rows_per_run must be between 100 and 5000000".to_owned(),
            ));
        }
        if !self.maximum_spread_basis_points.is_finite()
            || !(0.1..=10_000.0).contains(&self.maximum_spread_basis_points)
        {
            return Err(DomainError(
                "maximum_spread_basis_points is outside reviewed bounds".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactoryCounts {
    pub replay_packs: usize,
    pub input_events: usize,
    pub unique_events: usize,
    pub symbols: usize,
    pub reconstructed_points: usize,
    pub complete_points: usize,
    pub incomplete_points: usize,
    pub crossed_or_wide_points: usize,
    pub resolved_points: usize,
    pub ambiguous_points: usize,
    pub unresolved_points: usize,
    pub not_known_at_cutoff_points: usize,
    pub eligible_listings: usize,
    pub feature_rows: usize,
    pub matured_labels: usize,
    pub pending_labels: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryInspection {
    pub status: String,
    pub reason: String,
    pub counts: FactoryCounts,
    pub input_fingerprint: String,
    pub configuration_fingerprint: String,
    pub identity_policy_fingerprint: String,
    pub knowledge_time_start_utc: Option<Timestamp>,
    pub knowledge_time_end_utc: Option<Timestamp>,
}

impl FactoryInspection {
    #[must_use]
    pub fn to_json(&self, editable: bool) -> String {
        format!(
            concat!(
                "{{\"schema_version\":\"ml-data-factory-status-v1\",",
                "\"editable\":{},\"status\":\"{}\",\"reason\":\"{}\",",
                "\"counts\":{{\"replay_packs\":{},\"input_events\":{},",
                "\"unique_events\":{},\"symbols\":{},\"reconstructed_points\":{},",
                "\"complete_points\":{},\"incomplete_points\":{},",
                "\"crossed_or_wide_points\":{},\"resolved_points\":{},",
                "\"ambiguous_points\":{},\"unresolved_points\":{},",
                "\"not_known_at_cutoff_points\":{},\"eligible_listings\":{},",
                "\"feature_rows\":{},\"matured_labels\":{},\"pending_labels\":{}}},",
                "\"time_range\":{{\"knowledge_start_utc\":{},\"knowledge_end_utc\":{}}},",
                "\"lineage\":{{\"input_fingerprint\":\"{}\",",
                "\"configuration_fingerprint\":\"{}\",",
                "\"identity_policy_fingerprint\":\"{}\"}},",
                "\"storage\":{{\"source\":\"sealed-external-replay\",",
                "\"partitioning\":[\"knowledge-date\",\"security\",",
                "\"feature-set\",\"label-definition\"],",
                "\"compression\":\"mrlzss-v1\",",
                "\"redistribution_scope\":\"private-local-only\"}},",
                "\"automatic_model_training_permitted\":false,",
                "\"prediction_to_action_permitted\":false,",
                "\"broker_routing_permitted\":false,\"orders_permitted\":false}}\n"
            ),
            editable,
            json_escape(&self.status),
            json_escape(&self.reason),
            self.counts.replay_packs,
            self.counts.input_events,
            self.counts.unique_events,
            self.counts.symbols,
            self.counts.reconstructed_points,
            self.counts.complete_points,
            self.counts.incomplete_points,
            self.counts.crossed_or_wide_points,
            self.counts.resolved_points,
            self.counts.ambiguous_points,
            self.counts.unresolved_points,
            self.counts.not_known_at_cutoff_points,
            self.counts.eligible_listings,
            self.counts.feature_rows,
            self.counts.matured_labels,
            self.counts.pending_labels,
            optional_timestamp_json(self.knowledge_time_start_utc.as_ref()),
            optional_timestamp_json(self.knowledge_time_end_utc.as_ref()),
            self.input_fingerprint,
            self.configuration_fingerprint,
            self.identity_policy_fingerprint,
        )
    }
}

#[derive(Debug, Clone)]
pub struct MaterializationResult {
    pub materialization_id: String,
    pub manifest_path: PathBuf,
    pub inspection: FactoryInspection,
    pub feature_artifacts: Vec<CompressedArtifact>,
    pub label_artifacts: Vec<CompressedArtifact>,
    pub manifest_json: String,
}

impl MaterializationResult {
    #[must_use]
    pub fn to_json(&self) -> String {
        self.manifest_json.clone()
    }
}

#[derive(Debug, Clone)]
pub struct MlDataFactory {
    archive: LocalArchive,
    config: MlDataFactoryConfig,
}

impl MlDataFactory {
    #[must_use]
    pub fn new(archive: LocalArchive, config: MlDataFactoryConfig) -> Self {
        Self { archive, config }
    }

    pub fn inspect(
        &self,
        snapshots: &[SecurityMasterSnapshot],
        policy: &IdentityResolutionPolicy,
    ) -> Result<FactoryInspection, DomainError> {
        Ok(self.plan(snapshots, policy)?.inspection)
    }

    pub fn materialize(
        &self,
        snapshots: &[SecurityMasterSnapshot],
        policy: &IdentityResolutionPolicy,
    ) -> Result<MaterializationResult, DomainError> {
        let plan = self.plan(snapshots, policy)?;
        if plan.inspection.counts.replay_packs == 0 {
            return Err(DomainError(
                "no sealed external replay is available to materialize".to_owned(),
            ));
        }
        let mut feature_artifacts = Vec::new();
        for ((date, security), rows) in &plan.features_by_partition {
            let bytes = rows.join("\n") + "\n";
            let digest = sha256_hex(bytes.as_bytes());
            let path = PathBuf::from(format!(
                "warm/ml-datasets/provider={}/feature_set={}/label_definition={}/knowledge_date={}/security={}/content={}/features.jsonl.mrlz",
                partition_token(&self.config.provider_id),
                partition_token(&self.config.feature_set_version),
                partition_token(&self.config.label_definition_version),
                date,
                partition_token(security),
                digest,
            ));
            feature_artifacts.push(self.archive.write_compressed_jsonl(
                &path,
                bytes.as_bytes(),
                rows.len(),
            )?);
        }
        let mut label_artifacts = Vec::new();
        for ((date, security), rows) in &plan.labels_by_partition {
            let bytes = rows.join("\n") + "\n";
            let digest = sha256_hex(bytes.as_bytes());
            let path = PathBuf::from(format!(
                "warm/ml-labels/provider={}/feature_set={}/label_definition={}/maturity_date={}/security={}/content={}/labels.jsonl.mrlz",
                partition_token(&self.config.provider_id),
                partition_token(&self.config.feature_set_version),
                partition_token(&self.config.label_definition_version),
                date,
                partition_token(security),
                digest,
            ));
            label_artifacts.push(self.archive.write_compressed_jsonl(
                &path,
                bytes.as_bytes(),
                rows.len(),
            )?);
        }
        let materialization_id = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(&[
                &plan.inspection.input_fingerprint,
                &self.config.fingerprint,
                &policy.fingerprint,
                &plan.dataset_fingerprint,
            ]))
        );
        let manifest_json = manifest_json(
            &materialization_id,
            &plan,
            &feature_artifacts,
            &label_artifacts,
            &self.config,
        );
        let date = plan
            .inspection
            .knowledge_time_end_utc
            .as_ref()
            .map_or("unknown-date", Timestamp::date);
        let manifest_path = PathBuf::from(format!(
            "warm/ml-datasets/manifests/knowledge_date={}/{}.json",
            date,
            materialization_id.trim_start_matches("sha256:")
        ));
        self.archive.put_immutable_object(
            &manifest_path,
            manifest_json.as_bytes(),
            "application/json",
            1,
        )?;
        let index = format!("{}\n{}\n", materialization_id, manifest_path.display());
        self.archive.replace_index(
            Path::new("runtime/ml-data-factory/latest.mrindex"),
            index.as_bytes(),
        )?;
        Ok(MaterializationResult {
            materialization_id,
            manifest_path,
            inspection: plan.inspection,
            feature_artifacts,
            label_artifacts,
            manifest_json,
        })
    }

    fn plan(
        &self,
        snapshots: &[SecurityMasterSnapshot],
        policy: &IdentityResolutionPolicy,
    ) -> Result<FactoryPlan, DomainError> {
        let packs = self
            .archive
            .read_all_external_replay_packs(&self.config.provider_id)?;
        let pack_fingerprints = packs
            .iter()
            .map(|pack| format!("sha256:{}", pack.content_sha256))
            .collect::<Vec<_>>();
        let input_fingerprint = format!(
            "sha256:{}",
            sha256_hex(&encode_fields(
                &pack_fingerprints
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
            ))
        );
        let mut counts = FactoryCounts {
            replay_packs: packs.len(),
            input_events: packs.iter().map(|pack| pack.events.len()).sum(),
            ..FactoryCounts::default()
        };
        let events = unique_events(&packs)?;
        counts.unique_events = events.len();
        let reconstructed = reconstruct_points(&events)?;
        counts.symbols = reconstructed.len();
        counts.reconstructed_points = reconstructed.values().map(Vec::len).sum();
        let mut all_times = reconstructed
            .values()
            .flat_map(|points| points.iter().map(|point| point.knowledge_time.clone()))
            .collect::<Vec<_>>();
        all_times.sort();
        let mut eligible = BTreeMap::<String, Vec<ResolvedPoint>>::new();
        for (symbol, points) in reconstructed {
            for point in points {
                let Some(complete) = point.complete(&self.config, &mut counts)? else {
                    continue;
                };
                let resolution = resolve_symbol_across_snapshots(
                    snapshots,
                    &symbol,
                    complete.knowledge_time.clone(),
                    policy,
                )?;
                match resolution.status {
                    IdentityResolutionStatus::ResolvedProvisional => {
                        let selected = resolution.selected.ok_or_else(|| {
                            DomainError("resolved identity lacks a selected claim".to_owned())
                        })?;
                        counts.resolved_points += 1;
                        eligible
                            .entry(selected.claim.listing_id.clone())
                            .or_default()
                            .push(ResolvedPoint {
                                point: complete,
                                entity_id: selected.claim.issuer_id,
                                security_id: selected.claim.security_id,
                                listing_id: selected.claim.listing_id,
                                identity_resolution_id: resolution.resolution_id,
                            });
                    }
                    IdentityResolutionStatus::Ambiguous => counts.ambiguous_points += 1,
                    IdentityResolutionStatus::Unresolved => counts.unresolved_points += 1,
                    IdentityResolutionStatus::NotKnownAtCutoff => {
                        counts.not_known_at_cutoff_points += 1;
                    }
                }
            }
        }
        let mut features_by_partition = BTreeMap::<(String, String), Vec<String>>::new();
        let mut labels_by_partition = BTreeMap::<(String, String), Vec<String>>::new();
        let mut dataset_digest = Vec::<u8>::new();
        for points in eligible.values_mut() {
            points.sort_by(|left, right| {
                (&left.point.knowledge_time, &left.point.event_ids)
                    .cmp(&(&right.point.knowledge_time, &right.point.event_ids))
            });
            points.dedup_by(|left, right| left.point.knowledge_time == right.point.knowledge_time);
            if points.len() < self.config.minimum_complete_points_per_listing {
                continue;
            }
            counts.eligible_listings += 1;
            for index in (self.config.lookback_points - 1)..points.len() {
                if counts.feature_rows >= self.config.maximum_rows_per_run {
                    return Err(DomainError(
                        "ML data factory exceeded maximum_rows_per_run".to_owned(),
                    ));
                }
                let current = &points[index];
                let window = &points[index + 1 - self.config.lookback_points..=index];
                let row_id = feature_row_id(current, window, &self.config);
                let feature_json = feature_json(&row_id, current, window, &self.config, policy);
                dataset_digest.extend_from_slice(feature_json.as_bytes());
                dataset_digest.push(b'\n');
                features_by_partition
                    .entry((
                        current.point.knowledge_time.date().to_owned(),
                        current.security_id.clone(),
                    ))
                    .or_default()
                    .push(feature_json);
                counts.feature_rows += 1;
                if let Some(future) = points.get(index + self.config.horizon_points) {
                    let label_json = label_json(&row_id, current, future, &self.config);
                    dataset_digest.extend_from_slice(label_json.as_bytes());
                    dataset_digest.push(b'\n');
                    labels_by_partition
                        .entry((
                            future.point.knowledge_time.date().to_owned(),
                            current.security_id.clone(),
                        ))
                        .or_default()
                        .push(label_json);
                    counts.matured_labels += 1;
                } else {
                    counts.pending_labels += 1;
                }
            }
        }
        let status = if counts.matured_labels > 0 {
            "training-data-ready"
        } else if counts.resolved_points > 0 {
            "collecting"
        } else if counts.replay_packs > 0 {
            "quality-or-identity-review-required"
        } else {
            "waiting-for-sealed-replay"
        };
        let reason = status_reason(
            status,
            &counts,
            self.config.minimum_complete_points_per_listing,
        );
        Ok(FactoryPlan {
            inspection: FactoryInspection {
                status: status.to_owned(),
                reason,
                counts,
                input_fingerprint,
                configuration_fingerprint: self.config.fingerprint.clone(),
                identity_policy_fingerprint: policy.fingerprint.clone(),
                knowledge_time_start_utc: all_times.first().cloned(),
                knowledge_time_end_utc: all_times.last().cloned(),
            },
            pack_fingerprints,
            dataset_fingerprint: format!("sha256:{}", sha256_hex(&dataset_digest)),
            features_by_partition,
            labels_by_partition,
        })
    }
}

#[derive(Debug)]
struct FactoryPlan {
    inspection: FactoryInspection,
    pack_fingerprints: Vec<String>,
    dataset_fingerprint: String,
    features_by_partition: BTreeMap<(String, String), Vec<String>>,
    labels_by_partition: BTreeMap<(String, String), Vec<String>>,
}

#[derive(Debug, Clone)]
struct PointUpdate {
    event_time: Timestamp,
    knowledge_time: Timestamp,
    received_time: Timestamp,
    event_ids: BTreeSet<String>,
    receipt_ids: BTreeSet<String>,
    last_price_micros: Option<i64>,
    bid_micros: Option<i64>,
    ask_micros: Option<i64>,
    trade_size: Option<u64>,
    bid_size: Option<u64>,
    ask_size: Option<u64>,
}

#[derive(Debug, Clone)]
struct Point {
    event_time: Timestamp,
    knowledge_time: Timestamp,
    received_time: Timestamp,
    event_ids: Vec<String>,
    receipt_ids: Vec<String>,
    last_price_micros: Option<i64>,
    bid_micros: Option<i64>,
    ask_micros: Option<i64>,
    trade_size: Option<u64>,
    bid_size: Option<u64>,
    ask_size: Option<u64>,
}

#[derive(Debug, Clone)]
struct CompletePoint {
    event_time: Timestamp,
    knowledge_time: Timestamp,
    received_time: Timestamp,
    event_ids: Vec<String>,
    receipt_ids: Vec<String>,
    last_price_micros: i64,
    bid_micros: i64,
    ask_micros: i64,
    trade_size: u64,
    bid_size: u64,
    ask_size: u64,
}

impl Point {
    fn complete(
        &self,
        config: &MlDataFactoryConfig,
        counts: &mut FactoryCounts,
    ) -> Result<Option<CompletePoint>, DomainError> {
        let (Some(last), Some(bid), Some(ask), Some(trade_size), Some(bid_size), Some(ask_size)) = (
            self.last_price_micros,
            self.bid_micros,
            self.ask_micros,
            self.trade_size,
            self.bid_size,
            self.ask_size,
        ) else {
            counts.incomplete_points += 1;
            return Ok(None);
        };
        if bid > ask {
            counts.crossed_or_wide_points += 1;
            return Ok(None);
        }
        let midpoint = (bid as f64 + ask as f64) / 2.0;
        let spread = (ask - bid) as f64 / midpoint * 10_000.0;
        if !spread.is_finite() || spread > config.maximum_spread_basis_points {
            counts.crossed_or_wide_points += 1;
            return Ok(None);
        }
        counts.complete_points += 1;
        Ok(Some(CompletePoint {
            event_time: self.event_time.clone(),
            knowledge_time: self.knowledge_time.clone(),
            received_time: self.received_time.clone(),
            event_ids: self.event_ids.clone(),
            receipt_ids: self.receipt_ids.clone(),
            last_price_micros: last,
            bid_micros: bid,
            ask_micros: ask,
            trade_size,
            bid_size,
            ask_size,
        }))
    }
}

#[derive(Debug, Clone)]
struct ResolvedPoint {
    point: CompletePoint,
    entity_id: String,
    security_id: String,
    listing_id: String,
    identity_resolution_id: String,
}

fn unique_events(packs: &[ReplayPack]) -> Result<Vec<CanonicalEvent>, DomainError> {
    let mut events = BTreeMap::<String, CanonicalEvent>::new();
    for event in packs.iter().flat_map(|pack| &pack.events) {
        if let Some(existing) = events.get_mut(&event.event_id) {
            existing.merge_receipt(event)?;
        } else {
            events.insert(event.event_id.clone(), event.clone());
        }
    }
    Ok(events.into_values().collect())
}

fn reconstruct_points(
    events: &[CanonicalEvent],
) -> Result<BTreeMap<String, Vec<Point>>, DomainError> {
    let prefix = "listing:provider-projection:alpaca:";
    let mut grouped = BTreeMap::<String, BTreeMap<(Timestamp, u64), Vec<&CanonicalEvent>>>::new();
    for event in events {
        let Some(symbol) = event.subject_id.strip_prefix(prefix) else {
            continue;
        };
        let event_time = event
            .occurred_at_utc
            .clone()
            .unwrap_or_else(|| event.first_seen_at_utc.clone());
        grouped
            .entry(symbol.to_owned())
            .or_default()
            .entry((event_time, event.source_sequence / 8))
            .or_default()
            .push(event);
    }
    let mut result = BTreeMap::new();
    for (symbol, groups) in grouped {
        let mut updates = Vec::new();
        for ((event_time, _), group) in groups {
            let knowledge_time = group
                .iter()
                .map(|event| &event.first_seen_at_utc)
                .max()
                .cloned()
                .ok_or_else(|| DomainError("external point group is empty".to_owned()))?;
            let received_time = group
                .iter()
                .map(|event| &event.received_at_utc)
                .max()
                .cloned()
                .ok_or_else(|| DomainError("external point group is empty".to_owned()))?;
            let mut update = PointUpdate {
                event_time,
                knowledge_time,
                received_time,
                event_ids: BTreeSet::new(),
                receipt_ids: BTreeSet::new(),
                last_price_micros: None,
                bid_micros: None,
                ask_micros: None,
                trade_size: None,
                bid_size: None,
                ask_size: None,
            };
            for event in group {
                update.event_ids.insert(event.event_id.clone());
                update.receipt_ids.extend(event.receipt_ids.iter().cloned());
                match event.measure.as_str() {
                    "last_price_usd" => {
                        update.last_price_micros = Some(decimal_micros(&event.value)?)
                    }
                    "bid_price_usd" => update.bid_micros = Some(decimal_micros(&event.value)?),
                    "ask_price_usd" => update.ask_micros = Some(decimal_micros(&event.value)?),
                    "trade_size_shares" => update.trade_size = Some(positive_u64(&event.value)?),
                    "bid_size_round_lots" => update.bid_size = Some(positive_u64(&event.value)?),
                    "ask_size_round_lots" => update.ask_size = Some(positive_u64(&event.value)?),
                    _ => {}
                }
            }
            updates.push(update);
        }
        updates.sort_by(|left, right| {
            (&left.knowledge_time, &left.event_time, &left.event_ids).cmp(&(
                &right.knowledge_time,
                &right.event_time,
                &right.event_ids,
            ))
        });
        let mut last_price = None;
        let mut bid = None;
        let mut ask = None;
        let mut trade_size = None;
        let mut bid_size = None;
        let mut ask_size = None;
        let mut points = Vec::new();
        for update in updates {
            last_price = update.last_price_micros.or(last_price);
            bid = update.bid_micros.or(bid);
            ask = update.ask_micros.or(ask);
            trade_size = update.trade_size.or(trade_size);
            bid_size = update.bid_size.or(bid_size);
            ask_size = update.ask_size.or(ask_size);
            points.push(Point {
                event_time: update.event_time,
                knowledge_time: update.knowledge_time,
                received_time: update.received_time,
                event_ids: update.event_ids.into_iter().collect(),
                receipt_ids: update.receipt_ids.into_iter().collect(),
                last_price_micros: last_price,
                bid_micros: bid,
                ask_micros: ask,
                trade_size,
                bid_size,
                ask_size,
            });
        }
        result.insert(symbol, points);
    }
    Ok(result)
}

fn feature_row_id(
    current: &ResolvedPoint,
    window: &[ResolvedPoint],
    config: &MlDataFactoryConfig,
) -> String {
    let event_ids = window
        .iter()
        .flat_map(|point| point.point.event_ids.iter().map(String::as_str))
        .collect::<Vec<_>>();
    format!(
        "sha256:{}",
        sha256_hex(&encode_fields(&[
            &current.listing_id,
            current.point.knowledge_time.as_str(),
            &config.feature_set_version,
            &config.label_definition_version,
            &sha256_hex(&encode_fields(&event_ids)),
        ]))
    )
}

fn feature_json(
    row_id: &str,
    current: &ResolvedPoint,
    window: &[ResolvedPoint],
    config: &MlDataFactoryConfig,
    policy: &IdentityResolutionPolicy,
) -> String {
    let midpoints = window
        .iter()
        .map(|item| midpoint(&item.point))
        .collect::<Vec<_>>();
    let last = midpoints.len() - 1;
    let moves = midpoints
        .windows(2)
        .map(|pair| basis_points(pair[1], pair[0]))
        .collect::<Vec<_>>();
    let mean = midpoints.iter().sum::<f64>() / midpoints.len() as f64;
    let spread =
        (current.point.ask_micros - current.point.bid_micros) as f64 / midpoints[last] * 10_000.0;
    let quote_total = current.point.bid_size + current.point.ask_size;
    let imbalance =
        (current.point.bid_size as f64 - current.point.ask_size as f64) / quote_total as f64;
    let mean_trade_size = window
        .iter()
        .map(|item| item.point.trade_size as f64)
        .sum::<f64>()
        / window.len() as f64;
    let features = [
        basis_points(midpoints[last], midpoints[last - 1]),
        basis_points(midpoints[last], midpoints[last - 3]),
        basis_points(midpoints[last], mean),
        moves.iter().map(|value| value.abs()).sum::<f64>() / moves.len() as f64,
        spread,
        imbalance,
        basis_points(current.point.trade_size as f64, mean_trade_size),
        basis_points(current.point.last_price_micros as f64, midpoints[last]),
    ];
    let feature_pairs = FEATURE_NAMES
        .iter()
        .zip(features)
        .map(|(name, value)| format!("\"{name}\":{value:.9}"))
        .collect::<Vec<_>>()
        .join(",");
    let feature_events = window
        .iter()
        .flat_map(|item| item.point.event_ids.iter())
        .map(|event| format!("\"{}\"", json_escape(event)))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        concat!(
            "{{\"schema_version\":\"ml-feature-row-v1\",\"row_id\":\"{}\",",
            "\"entity_id\":\"{}\",\"security_id\":\"{}\",\"listing_id\":\"{}\",",
            "\"source_event_time_utc\":\"{}\",\"as_of_knowledge_time_utc\":\"{}\",",
            "\"received_at_utc\":\"{}\",\"feature_set_version\":\"{}\",",
            "\"label_definition_version\":\"{}\",\"features\":{{{}}},",
            "\"feature_event_ids\":[{}],\"receipt_ids\":[{}],",
            "\"identity_resolution_id\":\"{}\",",
            "\"identity_policy_fingerprint\":\"{}\",",
            "\"configuration_fingerprint\":\"{}\",",
            "\"truth_status\":\"derived-training-feature-not-canonical-truth\",",
            "\"fictional\":false}}"
        ),
        row_id,
        json_escape(&current.entity_id),
        json_escape(&current.security_id),
        json_escape(&current.listing_id),
        current.point.event_time,
        current.point.knowledge_time,
        current.point.received_time,
        config.feature_set_version,
        config.label_definition_version,
        feature_pairs,
        feature_events,
        json_string_array(&current.point.receipt_ids),
        current.identity_resolution_id,
        policy.fingerprint,
        config.fingerprint,
    )
}

fn label_json(
    row_id: &str,
    current: &ResolvedPoint,
    future: &ResolvedPoint,
    config: &MlDataFactoryConfig,
) -> String {
    let target = basis_points(midpoint(&future.point), midpoint(&current.point));
    format!(
        concat!(
            "{{\"schema_version\":\"ml-label-row-v1\",\"feature_row_id\":\"{}\",",
            "\"listing_id\":\"{}\",\"label_definition_version\":\"{}\",",
            "\"label_matured_at_utc\":\"{}\",",
            "\"future_midpoint_return_basis_points\":{:.9},",
            "\"label_event_ids\":[{}],\"receipt_ids\":[{}],",
            "\"truth_status\":\"matured-derived-label-not-canonical-truth\",",
            "\"fictional\":false}}"
        ),
        row_id,
        json_escape(&current.listing_id),
        config.label_definition_version,
        future.point.knowledge_time,
        target,
        json_string_array(&future.point.event_ids),
        json_string_array(&future.point.receipt_ids),
    )
}

fn manifest_json(
    materialization_id: &str,
    plan: &FactoryPlan,
    features: &[CompressedArtifact],
    labels: &[CompressedArtifact],
    config: &MlDataFactoryConfig,
) -> String {
    let artifact_json = |items: &[CompressedArtifact]| {
        items
            .iter()
            .map(|item| {
                format!(
                    concat!(
                        "{{\"path\":\"{}\",\"record_count\":{},",
                        "\"compressed_bytes\":{},\"uncompressed_bytes\":{},",
                        "\"stored_fingerprint\":\"sha256:{}\",",
                        "\"content_fingerprint\":\"sha256:{}\"}}"
                    ),
                    json_escape(&item.object.relative_path.to_string_lossy()),
                    item.object.record_count,
                    item.object.byte_length,
                    item.uncompressed_byte_length,
                    item.object.sha256,
                    item.content_sha256,
                )
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    let packs = plan
        .pack_fingerprints
        .iter()
        .map(|value| format!("\"{value}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        concat!(
            "{{\"schema_version\":\"ml-data-materialization-v1\",",
            "\"materialization_id\":\"{}\",\"status\":\"{}\",",
            "\"fictional\":false,\"provider_id\":\"{}\",",
            "\"feature_set_version\":\"{}\",",
            "\"label_definition_version\":\"{}\",",
            "\"generated_from_data_at_utc\":{},",
            "\"counts\":{{\"source_packs\":{},\"source_events\":{},",
            "\"resolved_points\":{},\"eligible_listings\":{},",
            "\"feature_rows\":{},\"matured_labels\":{},\"pending_labels\":{}}},",
            "\"quality\":{{\"status\":\"{}\",\"reason\":\"{}\",",
            "\"incomplete_points\":{},\"crossed_or_wide_points\":{},",
            "\"ambiguous_points\":{},\"unresolved_points\":{},",
            "\"not_known_at_cutoff_points\":{}}},",
            "\"lineage\":{{\"source_pack_fingerprints\":[{}],",
            "\"input_fingerprint\":\"{}\",\"dataset_fingerprint\":\"{}\",",
            "\"configuration_fingerprint\":\"{}\",",
            "\"identity_policy_fingerprint\":\"{}\"}},",
            "\"storage\":{{\"compression\":\"mrlzss-v1\",",
            "\"redistribution_scope\":\"private-local-only\",",
            "\"feature_artifacts\":[{}],\"label_artifacts\":[{}]}},",
            "\"controls\":{{\"sealed_replay_only\":true,",
            "\"knowledge_time_identity_resolution\":true,",
            "\"future_labels_physically_separate\":true,",
            "\"automatic_model_training_permitted\":false,",
            "\"prediction_to_action_permitted\":false,",
            "\"broker_routing_permitted\":false,\"orders_permitted\":false}}}}\n"
        ),
        materialization_id,
        plan.inspection.status,
        config.provider_id,
        config.feature_set_version,
        config.label_definition_version,
        optional_timestamp_json(plan.inspection.knowledge_time_end_utc.as_ref()),
        plan.inspection.counts.replay_packs,
        plan.inspection.counts.unique_events,
        plan.inspection.counts.resolved_points,
        plan.inspection.counts.eligible_listings,
        plan.inspection.counts.feature_rows,
        plan.inspection.counts.matured_labels,
        plan.inspection.counts.pending_labels,
        if plan.inspection.status == "training-data-ready" {
            "pass"
        } else {
            "review-required"
        },
        json_escape(&plan.inspection.reason),
        plan.inspection.counts.incomplete_points,
        plan.inspection.counts.crossed_or_wide_points,
        plan.inspection.counts.ambiguous_points,
        plan.inspection.counts.unresolved_points,
        plan.inspection.counts.not_known_at_cutoff_points,
        packs,
        plan.inspection.input_fingerprint,
        plan.dataset_fingerprint,
        plan.inspection.configuration_fingerprint,
        plan.inspection.identity_policy_fingerprint,
        artifact_json(features),
        artifact_json(labels),
    )
}

fn status_reason(status: &str, counts: &FactoryCounts, minimum: usize) -> String {
    match status {
        "training-data-ready" => format!(
            "{} matured labels are stored separately and ready for governed evaluation.",
            counts.matured_labels
        ),
        "collecting" => format!(
            "Resolved observations exist, but each listing needs at least {minimum} complete points before feature materialization."
        ),
        "quality-or-identity-review-required" => format!(
            "The sealed replay has observations, but {} were unresolved, {} were not known to the identity model at their cutoff, and {} failed quote completeness or spread checks.",
            counts.unresolved_points,
            counts.not_known_at_cutoff_points,
            counts.incomplete_points + counts.crossed_or_wide_points,
        ),
        _ => "Seal an external observation replay before building a private training product."
            .to_owned(),
    }
}

fn midpoint(point: &CompletePoint) -> f64 {
    (point.bid_micros as f64 + point.ask_micros as f64) / 2.0
}

fn basis_points(current: f64, prior: f64) -> f64 {
    (current - prior) / prior * 10_000.0
}

fn decimal_micros(value: &str) -> Result<i64, DomainError> {
    let (whole, fractional) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fractional.bytes().all(|byte| byte.is_ascii_digit())
        || fractional.len() > 9
    {
        return Err(DomainError(format!("market decimal is invalid: {value}")));
    }
    let whole_value = whole
        .parse::<i64>()
        .map_err(|error| DomainError(format!("market decimal is invalid: {error}")))?;
    let mut micros_text = fractional.chars().take(6).collect::<String>();
    while micros_text.len() < 6 {
        micros_text.push('0');
    }
    let fractional_value = micros_text
        .parse::<i64>()
        .map_err(|error| DomainError(format!("market decimal is invalid: {error}")))?;
    let result = whole_value
        .checked_mul(1_000_000)
        .and_then(|base| base.checked_add(fractional_value))
        .ok_or_else(|| DomainError("market decimal exceeds integer bounds".to_owned()))?;
    if result <= 0 {
        return Err(DomainError("market decimal must be positive".to_owned()));
    }
    Ok(result)
}

fn positive_u64(value: &str) -> Result<u64, DomainError> {
    let parsed = value
        .parse::<u64>()
        .map_err(|error| DomainError(format!("market size is invalid: {error}")))?;
    if parsed == 0 {
        return Err(DomainError("market size must be positive".to_owned()));
    }
    Ok(parsed)
}

fn required<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, DomainError> {
    values
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| DomainError(format!("missing ML data factory config key: {key}")))
}

fn positive_usize(values: &BTreeMap<String, String>, key: &str) -> Result<usize, DomainError> {
    let parsed = required(values, key)?
        .parse::<usize>()
        .map_err(|error| DomainError(format!("{key} is invalid: {error}")))?;
    if parsed == 0 {
        return Err(DomainError(format!("{key} must be positive")));
    }
    Ok(parsed)
}

fn bounded_token(value: &str, maximum: usize) -> Result<String, DomainError> {
    if value.is_empty()
        || value.len() > maximum
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(DomainError(format!(
            "invalid bounded config token: {value}"
        )));
    }
    Ok(value.to_owned())
}

fn partition_token(value: &str) -> String {
    value
        .chars()
        .take(160)
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn optional_timestamp_json(value: Option<&Timestamp>) -> String {
    value.map_or_else(|| "null".to_owned(), |timestamp| format!("\"{timestamp}\""))
}

fn json_string_array(values: &[String]) -> String {
    values
        .iter()
        .map(|value| format!("\"{}\"", json_escape(value)))
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use market_radar_connectors::{SecurityMasterClaim, SecurityMasterSnapshotMetadata};
    use market_radar_domain::{EventDraft, Fingerprints, ObservationKind};

    const CONFIG: &str = include_str!("../../../config/v2-ml-data-factory.conf");
    const IDENTITY_POLICY: &str = include_str!("../../../config/v2-identity-resolution.conf");
    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn config_is_strict_and_cannot_enable_actions() {
        let config = MlDataFactoryConfig::parse(CONFIG).unwrap();
        assert_eq!(config.lookback_points, 12);
        assert!(
            MlDataFactoryConfig::parse(&CONFIG.replace(
                "prediction_to_action_permitted=false",
                "prediction_to_action_permitted=true"
            ))
            .is_err()
        );
        assert!(MlDataFactoryConfig::parse(&format!("{CONFIG}unknown=value\n")).is_err());
    }

    #[test]
    fn market_decimal_preserves_six_place_storage_units() {
        assert_eq!(decimal_micros("126.550000").unwrap(), 126_550_000);
        assert_eq!(decimal_micros("1.2").unwrap(), 1_200_000);
        assert!(decimal_micros("-1.0").is_err());
    }

    #[test]
    fn materialization_keeps_features_and_matured_labels_separate() {
        let root = temporary_root();
        let archive = LocalArchive::new(&root).unwrap();
        let events = external_events(50);
        archive
            .write_external_replay_pack("alpaca-market-data", "2026-12-19", &events)
            .unwrap();
        let config = MlDataFactoryConfig::parse(CONFIG).unwrap();
        let factory = MlDataFactory::new(archive, config);
        let policy = IdentityResolutionPolicy::parse(IDENTITY_POLICY).unwrap();
        let snapshots = vec![security_snapshot("2026-12-19T14:29:00.000000Z")];

        let inspection = factory.inspect(&snapshots, &policy).unwrap();
        assert_eq!(inspection.status, "training-data-ready");
        assert_eq!(inspection.counts.reconstructed_points, 50);
        assert_eq!(inspection.counts.resolved_points, 50);
        assert_eq!(inspection.counts.feature_rows, 39);
        assert_eq!(inspection.counts.matured_labels, 34);
        assert_eq!(inspection.counts.pending_labels, 5);

        let first = factory.materialize(&snapshots, &policy).unwrap();
        let second = factory.materialize(&snapshots, &policy).unwrap();
        assert_eq!(first.materialization_id, second.materialization_id);
        assert_eq!(first.manifest_json, second.manifest_json);
        assert_eq!(first.feature_artifacts.len(), 1);
        assert_eq!(first.label_artifacts.len(), 1);
        assert!(
            first.feature_artifacts[0]
                .object
                .relative_path
                .to_string_lossy()
                .contains("warm/ml-datasets/")
        );
        assert!(
            first.label_artifacts[0]
                .object
                .relative_path
                .to_string_lossy()
                .contains("warm/ml-labels/")
        );
        assert!(
            first
                .manifest_json
                .contains("\"future_labels_physically_separate\":true")
        );
        assert!(first.manifest_json.contains("\"orders_permitted\":false"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn identity_snapshot_received_later_cannot_leak_backward() {
        let root = temporary_root();
        let archive = LocalArchive::new(&root).unwrap();
        archive
            .write_external_replay_pack("alpaca-market-data", "2026-12-19", &external_events(50))
            .unwrap();
        let factory = MlDataFactory::new(archive, MlDataFactoryConfig::parse(CONFIG).unwrap());
        let policy = IdentityResolutionPolicy::parse(IDENTITY_POLICY).unwrap();
        let inspection = factory
            .inspect(&[security_snapshot("2026-12-19T16:00:00.000000Z")], &policy)
            .unwrap();
        assert_eq!(inspection.counts.resolved_points, 0);
        assert_eq!(inspection.counts.not_known_at_cutoff_points, 50);
        assert_eq!(inspection.counts.feature_rows, 0);
        fs::remove_dir_all(root).unwrap();
    }

    fn temporary_root() -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("market-radar-ml-test-{}-{id}", std::process::id()))
    }

    fn security_snapshot(received_at: &str) -> SecurityMasterSnapshot {
        let claim = SecurityMasterClaim::fictional(
            "issuer:test-aapl".to_owned(),
            "security:test-aapl-common".to_owned(),
            "listing:test-aapl-nasdaq".to_owned(),
            "Test Apple".to_owned(),
            "AAPL".to_owned(),
            "NASDAQ".to_owned(),
            "https://example.invalid/security-master".to_owned(),
        )
        .unwrap();
        let at = Timestamp::parse(received_at).unwrap();
        SecurityMasterSnapshot::new(
            SecurityMasterSnapshotMetadata {
                provider_id: "fictional-market-session".to_owned(),
                source_url: "https://example.invalid/security-master".to_owned(),
                received_at_utc: at.clone(),
                computed_at_utc: at,
                raw_artifact_id: format!("sha256:{}", "a".repeat(64)),
                receipt_id: format!("sha256:{}", "b".repeat(64)),
                duplicate_claim_count: 0,
            },
            vec![claim],
        )
        .unwrap()
    }

    fn external_events(point_count: usize) -> Vec<CanonicalEvent> {
        let mut events = Vec::new();
        for index in 0..point_count {
            let minute = 30 + index / 60;
            let second = index % 60;
            let event_at =
                Timestamp::parse(&format!("2026-12-19T14:{minute:02}:{second:02}.100000Z"))
                    .unwrap();
            let known_at =
                Timestamp::parse(&format!("2026-12-19T14:{minute:02}:{second:02}.200000Z"))
                    .unwrap();
            let base = u64::try_from(index).unwrap() * 8;
            let price = 100_000_000_i64 + i64::try_from(index).unwrap() * 10_000;
            let values = [
                (
                    ObservationKind::Trade,
                    "bid_price_usd",
                    price - 5_000,
                    0_u64,
                ),
                (
                    ObservationKind::Trade,
                    "ask_price_usd",
                    price + 5_000,
                    1_u64,
                ),
                (ObservationKind::Trade, "bid_size_round_lots", 10, 2_u64),
                (ObservationKind::Trade, "ask_size_round_lots", 12, 3_u64),
                (ObservationKind::Trade, "last_price_usd", price, 4_u64),
                (ObservationKind::Trade, "trade_size_shares", 5, 5_u64),
            ];
            for (kind, measure, raw_value, offset) in values {
                let value = if measure.ends_with("_usd") {
                    format!("{}.{:06}", raw_value / 1_000_000, raw_value % 1_000_000)
                } else {
                    raw_value.to_string()
                };
                events.push(CanonicalEvent::from_draft(
                    EventDraft {
                        kind,
                        subject_id: "listing:provider-projection:alpaca:AAPL".to_owned(),
                        occurred_at_utc: Some(event_at.clone()),
                        published_at_utc: None,
                        source_sequence: base + offset,
                        source_url: "https://data.alpaca.markets/test".to_owned(),
                        measure: measure.to_owned(),
                        value,
                    },
                    format!("sha256:{:064x}", base + offset + 1),
                    format!("sha256:{:064x}", base + offset + 10_000),
                    known_at.clone(),
                    Fingerprints::default(),
                ));
            }
        }
        events
    }
}
