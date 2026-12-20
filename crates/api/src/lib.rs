//! End-to-end v2 vertical-slice orchestration and read-only HTTP routing.

mod daily_ingestion;
mod intraday;
mod market_recorder;
mod session_operations;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{TrySendError, sync_channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use market_radar_archive::{
    AuditBundle, DayManifest, LocalArchive, ReplayPack, copy_tree, verify_audit_bundle,
};
use market_radar_cdc::{
    CdcConfig, CdcSupervisor, CycleReport, FictionalInstrument, FictionalMarketSession,
};
use market_radar_config::{
    ConfigKind, ConfigRegistry, ConfigSnapshot, fingerprint as config_fingerprint,
};
use market_radar_connectors::{
    AlpacaAssetAdapter, AlpacaMarketDataAdapter, IdentityResolutionPolicy, LiveMarketConfig,
    LiveMarketSupervisor, MarketDataAdapter, SecCompanyTickerExchangeAdapter, SecurityMasterClaim,
    SecurityMasterIngestion, SecurityMasterRepository, SecurityMasterSnapshot,
    SecurityMasterSnapshotMetadata, SecurityMasterSourceConfig, resolve_symbol_across_snapshots,
};
use market_radar_domain::{
    CanonicalEvent, DomainError, Fingerprints, Timestamp, encode_fields, json_escape, sha256_hex,
};
use market_radar_fusion::{FusedFieldProjection, FusionPolicy, fuse_parallel};
use market_radar_intake::{
    CanonicalBatch, FixtureIntake, IngestionOutcome, IntakeLimits, IntakeRequest,
};
use market_radar_ml::{MlDataFactory, MlDataFactoryConfig};
use market_radar_replay::{ReplayResult, StateMachine, replay_parallel};
use market_radar_secrets::{AlpacaCredentialPair, ConnectorSecretConfig, MacOsKeychainVault};
use market_radar_simulation::{
    ConfiguredPaperSimulation, PaperSimulationReport, SimulationResult, SimulationScenario,
    simulate_parallel,
};

use crate::daily_ingestion::DailyIngestionCoordinator;
use crate::intraday::{
    IntradayPoint, SemanticStatePolicy, StrategyLabConfig, fingerprints_with_market_tape,
    project_intraday_points, run_strategy_lab_configured,
};
use crate::market_recorder::MarketSessionRecorder;
use crate::session_operations::{SessionOperations, SessionOperationsInput};

#[derive(Debug, Clone)]
pub struct SliceConfig {
    pub knowledge_date_utc: String,
    pub as_of_utc: Timestamp,
    pub audit_started_at_utc: Timestamp,
    pub audit_completed_at_utc: Timestamp,
    pub limits: IntakeLimits,
    pub simulation_seed: u64,
    pub inputs: Vec<IntakeRequest>,
}

impl SliceConfig {
    pub fn load(repo_root: &Path) -> Result<Self, DomainError> {
        let path = repo_root.join("config/v2-fictional-slice.conf");
        let text = fs::read_to_string(&path)?;
        let mut scalar = BTreeMap::<String, String>::new();
        let mut input_values = Vec::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| DomainError(format!("slice config line {} lacks '='", index + 1)))?;
            if key == "input" {
                input_values.push(value.to_owned());
            } else if scalar.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(DomainError(format!("duplicate slice config key: {key}")));
            }
        }
        require_value(&scalar, "pipeline_version")?;
        if require_value(&scalar, "environment")? != "fictional-demo" {
            return Err(DomainError(
                "the committed vertical slice must remain fictional-demo".to_owned(),
            ));
        }
        let knowledge_date_utc = require_value(&scalar, "knowledge_date_utc")?.to_owned();
        let limits = IntakeLimits {
            max_bytes: parse_number(&scalar, "max_bytes")?,
            max_records: parse_number(&scalar, "max_records")?,
            max_workers: parse_number(&scalar, "max_workers")?,
        }
        .validate()?;
        let inputs = input_values
            .iter()
            .map(|value| parse_input(repo_root, value))
            .collect::<Result<Vec<_>, _>>()?;
        if inputs.is_empty() {
            return Err(DomainError("slice config contains no inputs".to_owned()));
        }
        Ok(Self {
            knowledge_date_utc,
            as_of_utc: Timestamp::parse(require_value(&scalar, "as_of_utc")?)?,
            audit_started_at_utc: Timestamp::parse(require_value(
                &scalar,
                "audit_started_at_utc",
            )?)?,
            audit_completed_at_utc: Timestamp::parse(require_value(
                &scalar,
                "audit_completed_at_utc",
            )?)?,
            limits,
            simulation_seed: parse_number(&scalar, "simulation_seed")?,
            inputs,
        })
    }
}

fn parse_input(repo_root: &Path, value: &str) -> Result<IntakeRequest, DomainError> {
    let fields = value.split('|').collect::<Vec<_>>();
    if fields.len() != 6 {
        return Err(DomainError(
            "configured input must contain six pipe-delimited fields".to_owned(),
        ));
    }
    let relative = PathBuf::from(fields[4]);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(DomainError("configured fixture path is unsafe".to_owned()));
    }
    Ok(IntakeRequest {
        request_id: fields[0].to_owned(),
        connector_id: fields[1].to_owned(),
        source_id: fields[2].to_owned(),
        source_url: fields[3].to_owned(),
        path: repo_root.join(relative),
        received_at_utc: Timestamp::parse(fields[5])?,
    })
}

fn require_value<'a>(
    values: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str, DomainError> {
    values
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| DomainError(format!("missing slice config value: {key}")))
}

fn parse_number<T>(values: &BTreeMap<String, String>, key: &str) -> Result<T, DomainError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    require_value(values, key)?
        .parse::<T>()
        .map_err(|error| DomainError(format!("invalid numeric config value {key}: {error}")))
}

#[derive(Debug, Clone)]
pub struct PipelineResult {
    pub manifest_id: String,
    pub event_count: usize,
    pub receipt_count: usize,
    pub duplicate_receipts: usize,
    pub quarantined_receipts: usize,
    pub closing_state_fingerprint: String,
    pub simulation_results: Vec<SimulationResult>,
    pub fusion_projections: Vec<FusedFieldProjection>,
    pub audit_file_count: usize,
}

pub fn run_pipeline(
    repo_root: &Path,
    archive_root: &Path,
    audit_root: &Path,
) -> Result<PipelineResult, DomainError> {
    ConnectorSecretConfig::load(&repo_root.join("config/v2-connectors.conf"))
        .map_err(|error| DomainError(error.to_string()))?;
    SecurityMasterSourceConfig::parse(&fs::read_to_string(
        repo_root.join("config/v2-security-master.conf"),
    )?)?;
    let config = SliceConfig::load(repo_root)?;
    let state_machine_text = fs::read_to_string(repo_root.join("config/v2-state-machine.conf"))?;
    let fusion_policy_text = fs::read_to_string(repo_root.join("config/v2-fusion-policy.conf"))?;
    let state_machine = StateMachine::parse(&state_machine_text)?;
    let fusion_policy = FusionPolicy::parse(&fusion_policy_text)?;
    let build_identity = inspect_build_identity(repo_root);
    let mut fingerprints = build_fingerprints(repo_root)?;
    fingerprints.insert_sha256(
        "state_machine",
        state_machine.fingerprint.trim_start_matches("sha256:"),
    );
    fingerprints.insert_sha256(
        "fusion_policy",
        fusion_policy.policy_id.trim_start_matches("sha256:"),
    );

    let archive = LocalArchive::new(archive_root)?;
    let intake = FixtureIntake::new(archive.clone(), config.limits, fingerprints.clone())?;
    let outcomes = intake.ingest_many(config.inputs.clone())?;
    let batch = CanonicalBatch::from_outcomes(&outcomes)?;
    if batch.events.is_empty() {
        return Err(DomainError("all inputs were quarantined".to_owned()));
    }

    let event_tape = archive.write_event_tape(&config.knowledge_date_utc, &batch.events)?;
    archive.verify_object(&event_tape)?;
    let replay = replay_parallel(
        &batch.events,
        &state_machine,
        &fingerprints,
        &config.as_of_utc,
        config.limits.max_workers,
    )?;
    for report in &replay.validation_reports {
        archive.write_semantic_report(
            &config.knowledge_date_utc,
            &report.report_id,
            &report.to_json(),
        )?;
    }
    let state_json = replay.states_json();
    let state_projection_fingerprint = format!("sha256:{}", sha256_hex(state_json.as_bytes()));
    let state_object = archive.write_state_projection(
        &config.knowledge_date_utc,
        &state_machine.fingerprint,
        &state_json,
        &replay.closing_fingerprint,
        replay.states.len(),
    )?;
    archive.verify_object(&state_object)?;

    let fusion_projections = fuse_parallel(
        &batch.events,
        &fusion_policy,
        &config.as_of_utc,
        config.limits.max_workers,
    )?;
    let fusion_json = projection_array_json("derived-field-fusion", &fusion_projections);
    let fusion_object = archive.write_projection(
        &config.knowledge_date_utc,
        &fusion_policy.policy_id,
        "field-fusion",
        &fusion_json,
        fusion_projections.len(),
    )?;
    archive.verify_object(&fusion_object)?;

    let explanation_json = explanations_json(&replay, &batch.events);
    let explanation_fingerprint = format!("sha256:{}", sha256_hex(explanation_json.as_bytes()));
    let explanation_object = archive.write_projection(
        &config.knowledge_date_utc,
        &explanation_fingerprint,
        "state-explanations",
        &explanation_json,
        replay.states.len(),
    )?;
    archive.verify_object(&explanation_object)?;

    let simulation_results = simulate_parallel(
        &batch.events,
        &state_machine,
        &fingerprints,
        vec![SimulationScenario {
            name: "fictional-knowledge-time-baseline".to_owned(),
            seed: config.simulation_seed,
            knowledge_cutoff_utc: config.as_of_utc.clone(),
        }],
        config.limits.max_workers,
    )?;
    let manifest = DayManifest::new(
        config.knowledge_date_utc.clone(),
        &batch.events,
        event_tape,
        fingerprints.clone(),
        batch.duplicate_receipts,
        batch.quarantined_receipts,
    )?;
    let manifest_object = archive.write_day_manifest(&manifest)?;
    archive.verify_object(&manifest_object)?;

    write_audit_bundle(
        audit_root,
        &config,
        &outcomes,
        &batch,
        &replay,
        &fusion_projections,
        &simulation_results,
        &manifest,
        &explanation_json,
        &fingerprints,
        &state_projection_fingerprint,
        &build_identity,
    )?;
    let audit_file_count = verify_audit_bundle(audit_root)?;
    Ok(PipelineResult {
        manifest_id: manifest.manifest_id,
        event_count: batch.events.len(),
        receipt_count: outcomes.len(),
        duplicate_receipts: batch.duplicate_receipts,
        quarantined_receipts: batch.quarantined_receipts,
        closing_state_fingerprint: replay.closing_fingerprint,
        simulation_results,
        fusion_projections,
        audit_file_count,
    })
}

#[allow(clippy::too_many_arguments)]
fn write_audit_bundle(
    audit_root: &Path,
    config: &SliceConfig,
    outcomes: &[IngestionOutcome],
    batch: &CanonicalBatch,
    replay: &ReplayResult,
    fusion: &[FusedFieldProjection],
    simulations: &[SimulationResult],
    manifest: &DayManifest,
    explanation_json: &str,
    fingerprints: &Fingerprints,
    state_projection_fingerprint: &str,
    build_identity: &BuildIdentity,
) -> Result<(), DomainError> {
    let mut bundle = AuditBundle::new(audit_root);
    bundle.add_text(
        "audit-run.json",
        format!(
            concat!(
                "{{\"audit_schema_version\":\"1.0.0\",\"scope\":\"fictional-rust-vertical-slice\",",
                "\"status\":\"pass\",\"started_at_utc\":\"{}\",",
                "\"completed_at_utc\":\"{}\",\"source_commit\":{},\"dirty_state\":{},",
                "\"controls\":[\"MR-DATA\",\"MR-SEM\",\"MR-REP\",\"MR-DEMO\",\"MR-SEC\"],",
                "\"validator_limitation\":\"Typed vertical-slice SHACL subset; complete SHACL remains a separate semantic CI gate.\"}}\n"
            ),
            config.audit_started_at_utc,
            config.audit_completed_at_utc,
            build_identity
                .source_commit
                .as_deref()
                .map_or_else(|| "null".to_owned(), |value| format!("\"{}\"", json_escape(value))),
            build_identity.dirty_state
        ),
    );
    let receipt_ids = outcomes
        .iter()
        .map(|outcome| format!("\"{}\"", outcome.receipt.receipt_id))
        .collect::<Vec<_>>()
        .join(",");
    bundle.add_text(
        "inputs.json",
        format!(
            "{{\"fictional\":true,\"receipt_count\":{},\"receipt_ids\":[{}],\"configuration_fingerprint\":\"{}\"}}\n",
            outcomes.len(),
            receipt_ids,
            fingerprints.get("configuration").unwrap_or("missing")
        ),
    );
    let fusion_conflicts = fusion
        .iter()
        .filter(|projection| projection.conflicting_values)
        .count();
    let simulation_json = simulations
        .iter()
        .map(SimulationResult::to_json)
        .collect::<Vec<_>>()
        .join(",");
    bundle.add_text(
        "results.json",
        format!(
            concat!(
                "{{\"manifest_id\":\"{}\",\"event_count\":{},\"duplicate_event_count\":{},",
                "\"duplicate_receipt_count\":{},\"quarantined_receipt_count\":{},",
                "\"closing_state_fingerprint\":\"{}\",\"state_projection_fingerprint\":\"{}\",",
                "\"semantic_transition_count\":{},\"fusion_projection_count\":{},",
                "\"fusion_conflict_count\":{},\"simulations\":[{}]}}\n"
            ),
            manifest.manifest_id,
            batch.events.len(),
            batch.duplicate_events,
            batch.duplicate_receipts,
            batch.quarantined_receipts,
            replay.closing_fingerprint,
            state_projection_fingerprint,
            replay.transitions.len(),
            fusion.len(),
            fusion_conflicts,
            simulation_json
        ),
    );
    bundle.add_text(
        "findings.trig",
        format!(
            concat!(
                "@prefix mr: <https://example.org/market-radar/> .\n",
                "@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n",
                "<urn:market-radar:audit:fictional-slice> a mr:AuditReport ;\n",
                "  mr:isFictional true ;\n",
                "  mr:hasFingerprint \"{}\" ;\n",
                "  mr:hasFinding <urn:market-radar:finding:typed-shacl-limitation> .\n",
                "<urn:market-radar:finding:typed-shacl-limitation> a mr:AuditFinding ;\n",
                "  mr:findingSeverity \"accepted-limitation\" ;\n",
                "  mr:description \"The Rust gate implements the typed vertical-slice subset; complete SHACL runs separately.\" .\n"
            ),
            manifest.manifest_id
        ),
    );
    bundle.add_text("manifests/day-manifest.json", manifest.to_json());
    bundle.add_text("query-results/state-explanations.json", explanation_json);
    bundle.add_text(
        "query-results/field-fusion.json",
        projection_array_json("derived-field-fusion", fusion),
    );
    bundle.add_text(
        "test-results/vertical-slice-controls.json",
        format!(
            "{{\"status\":\"pass\",\"quality_reports\":{},\"semantic_transition_reports\":{},\"restore_required\":true}}\n",
            outcomes.len(),
            replay.validation_reports.len()
        ),
    );
    bundle.add_text(
        "logs/run.jsonl",
        format!(
            "{{\"level\":\"info\",\"event\":\"vertical_slice_complete\",\"manifest_id\":\"{}\",\"redacted\":true}}\n",
            manifest.manifest_id
        ),
    );
    for outcome in outcomes {
        bundle.add_text(
            format!(
                "quality/{}.json",
                outcome
                    .quality_report
                    .report_id
                    .trim_start_matches("sha256:")
            ),
            outcome.quality_report.to_json(),
        );
    }
    bundle.write()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BuildIdentity {
    source_commit: Option<String>,
    dirty_state: bool,
}

fn inspect_build_identity(repo_root: &Path) -> BuildIdentity {
    let commit = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let dirty_state = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(repo_root)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .is_none_or(|output| !output.stdout.is_empty());
    BuildIdentity {
        source_commit: commit,
        dirty_state,
    }
}

fn projection_array_json(kind: &str, projections: &[FusedFieldProjection]) -> String {
    format!(
        "{{\"projection_type\":\"{}\",\"projections\":[{}]}}\n",
        kind,
        projections
            .iter()
            .map(FusedFieldProjection::to_json)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn explanations_json(replay: &ReplayResult, events: &[CanonicalEvent]) -> String {
    let explanations = replay
        .states
        .keys()
        .filter_map(|subject| replay.explanation_json(subject, events))
        .map(|value| value.trim().to_owned())
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"explanations\":[{explanations}]}}\n")
}

pub fn build_fingerprints(repo_root: &Path) -> Result<Fingerprints, DomainError> {
    let mut fingerprints = Fingerprints::default();
    fingerprints.insert_sha256(
        "schema",
        sha256_hex(&fs::read(
            repo_root.join("archives/manifests/archive-manifest.schema.json"),
        )?),
    );
    let ontology_paths = [
        "ontology/market-radar-core.ttl",
        "ontology/market-radar-security-master.ttl",
        "ontology/market-radar-truth-surface.ttl",
        "ontology/market-radar-intraday.ttl",
        "ontology/market-radar-data-products.ttl",
        "ontology/market-radar-paper-simulation.ttl",
        "ontology/market-radar-regimes.ttl",
        "ontology/market-radar-objectives.ttl",
        "ontology/market-radar-ui.ttl",
        "ontology/taxonomies/entity-types.ttl",
        "ontology/taxonomies/event-types.ttl",
        "ontology/taxonomies/industry-naics-2022-sectors.ttl",
        "ontology/taxonomies/instrument-types.ttl",
        "ontology/taxonomies/market-metadata.ttl",
        "ontology/taxonomies/relationship-types.ttl",
        "ontology/taxonomies/uncertainty-and-evidence.ttl",
    ];
    let mut ontology = Vec::new();
    for relative in ontology_paths {
        ontology.extend_from_slice(&encode_fields(&[
            relative,
            &sha256_hex(&fs::read(repo_root.join(relative))?),
        ]));
    }
    fingerprints.insert_sha256("ontology", sha256_hex(&ontology));
    fingerprints.insert_sha256(
        "shapes",
        sha256_hex(&fs::read(
            repo_root.join("ontology/market-radar-shapes.ttl"),
        )?),
    );
    let config_paths = [
        "config/v2-connectors.conf",
        "config/v2-fictional-slice.conf",
        "config/v2-ingestion.conf",
        "config/v2-identity-resolution.conf",
        "config/v2-security-master.conf",
        "config/v2-market-recorder.conf",
        "config/v2-daily-ingestion.conf",
        "config/v2-session-operations.conf",
        "config/v2-state-machine.conf",
        "config/v2-fusion-policy.conf",
        "config/v2-paper-simulation.conf",
        "config/v2-market-states.conf",
        "config/v2-strategy-lab.conf",
        "archives/fixtures/fictional-stream/intraday-session.mrscenario",
    ];
    let mut configuration = Vec::new();
    for relative in config_paths {
        configuration.extend_from_slice(&encode_fields(&[
            relative,
            &sha256_hex(&fs::read(repo_root.join(relative))?),
        ]));
    }
    fingerprints.insert_sha256("configuration", sha256_hex(&configuration));
    fingerprints.insert_sha256("code", fingerprint_code(repo_root)?);
    fingerprints.insert_sha256(
        "runtime",
        sha256_hex(
            format!(
                "market-radar-rust-v2/{}/{}/{}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            )
            .as_bytes(),
        ),
    );
    Ok(fingerprints)
}

fn fingerprint_code(repo_root: &Path) -> Result<String, DomainError> {
    let mut files = Vec::new();
    collect_code_files(&repo_root.join("crates"), &mut files)?;
    files.push(repo_root.join("Cargo.toml"));
    files.push(repo_root.join("rust-toolchain.toml"));
    files.sort();
    let mut content = Vec::new();
    for path in files {
        let relative = path
            .strip_prefix(repo_root)
            .map_err(|error| DomainError(format!("code path is outside repository: {error}")))?;
        content.extend_from_slice(&encode_fields(&[
            &relative.to_string_lossy(),
            &sha256_hex(&fs::read(&path)?),
        ]));
    }
    Ok(sha256_hex(&content))
}

fn collect_code_files(root: &Path, files: &mut Vec<PathBuf>) -> Result<(), DomainError> {
    let mut entries = fs::read_dir(root)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        if entry.file_type()?.is_dir() {
            collect_code_files(&entry.path(), files)?;
        } else if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "rs")
            || entry.file_name() == "Cargo.toml"
        {
            files.push(entry.path());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    pub event_count: usize,
    pub closing_state_fingerprint: String,
    pub audit_file_count: usize,
}

pub fn verify_restore(
    repo_root: &Path,
    archive_root: &Path,
    audit_root: &Path,
) -> Result<VerificationReport, DomainError> {
    let config = SliceConfig::load(repo_root)?;
    let machine = StateMachine::parse(&fs::read_to_string(
        repo_root.join("config/v2-state-machine.conf"),
    )?)?;
    let fusion_policy = FusionPolicy::parse(&fs::read_to_string(
        repo_root.join("config/v2-fusion-policy.conf"),
    )?)?;
    let mut fingerprints = build_fingerprints(repo_root)?;
    fingerprints.insert_sha256(
        "state_machine",
        machine.fingerprint.trim_start_matches("sha256:"),
    );
    fingerprints.insert_sha256(
        "fusion_policy",
        fusion_policy.policy_id.trim_start_matches("sha256:"),
    );
    let archive = LocalArchive::new(archive_root)?;
    let tape_path = archive.find_unique("events.mrtape")?;
    archive.verify_sidecar(&tape_path)?;
    let manifest_path = archive.find_unique("day-manifest.json")?;
    archive.verify_sidecar(&manifest_path)?;
    let events = archive.read_event_tape(&tape_path)?;
    let replay = replay_parallel(
        &events,
        &machine,
        &fingerprints,
        &config.as_of_utc,
        config.limits.max_workers,
    )?;
    let stored_fingerprint = fs::read_to_string(archive.find_unique("closing-state.sha256")?)?;
    if stored_fingerprint.trim() != replay.closing_fingerprint {
        return Err(DomainError(
            "restored replay does not reproduce closing state fingerprint".to_owned(),
        ));
    }
    let audit_file_count = verify_audit_bundle(audit_root)?;
    Ok(VerificationReport {
        event_count: events.len(),
        closing_state_fingerprint: replay.closing_fingerprint,
        audit_file_count,
    })
}

pub fn restore_and_verify(
    repo_root: &Path,
    source_archive: &Path,
    destination_archive: &Path,
    audit_root: &Path,
) -> Result<VerificationReport, DomainError> {
    copy_tree(source_archive, destination_archive)?;
    verify_restore(repo_root, destination_archive, audit_root)
}

const MAX_CONFIG_BYTES: usize = 16_384;
const MAX_INTAKE_BYTES: usize = 1_048_576;
const MAX_ML_LAB_REPORT_BYTES: u64 = 1_048_576;
const MAX_RECENT_INTAKES: usize = 20;
const DEFAULT_REPLAY_POINTS: usize = 2_000;
const MAX_REPLAY_POINTS: usize = 10_000;
const MAX_PROJECTION_CACHE_ENTRIES: usize = 512;
static INTAKE_REQUEST_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfigAuditEntry {
    revision: u64,
    kind: ConfigKind,
    prior_fingerprint: String,
    active_fingerprint: String,
    activated_at_utc: Timestamp,
    actor: String,
    reload_class: String,
}

impl ConfigAuditEntry {
    fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"revision\":{},\"kind\":\"{}\",",
                "\"prior_fingerprint\":\"{}\",\"active_fingerprint\":\"{}\",",
                "\"activated_at_utc\":\"{}\",\"actor\":\"{}\",",
                "\"reload_class\":\"{}\"}}"
            ),
            self.revision,
            self.kind.token(),
            self.prior_fingerprint,
            self.active_fingerprint,
            self.activated_at_utc,
            json_escape(&self.actor),
            self.reload_class
        )
    }
}

#[derive(Debug, Clone)]
struct RuntimeConfiguration {
    machine: StateMachine,
    machine_text: String,
    machine_version: String,
    fusion_policy: FusionPolicy,
    fusion_policy_text: String,
    max_workers: usize,
    semantic_state_policy: SemanticStatePolicy,
    strategy_lab: StrategyLabConfig,
    paper_simulation: ConfiguredPaperSimulation,
    ingestion_text: String,
    revision: u64,
    audit: Vec<ConfigAuditEntry>,
}

impl RuntimeConfiguration {
    fn runtime_fingerprint(&self) -> String {
        format!("runtime-workers:{}", self.max_workers)
    }

    fn to_json(&self, editable: bool, documents: &str, pending_restart: bool) -> String {
        let audit = self
            .audit
            .iter()
            .map(ConfigAuditEntry::to_json)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"editable\":{},\"scope\":\"server-runtime\",\"revision\":{},",
                "\"max_workers\":{},",
                "\"state_machine\":{{\"fingerprint\":\"{}\",\"version\":\"{}\",\"text\":\"{}\"}},",
                "\"fusion_policy\":{{\"fingerprint\":\"{}\",\"version\":\"{}\",\"text\":\"{}\"}},",
                "\"pending_restart\":{},\"documents\":[{}],\"audit\":[{}]}}\n"
            ),
            editable,
            self.revision,
            self.max_workers,
            self.machine.fingerprint,
            json_escape(&self.machine_version),
            json_escape(&self.machine_text),
            self.fusion_policy.policy_id,
            json_escape(&self.fusion_policy.version),
            json_escape(&self.fusion_policy_text),
            pending_restart,
            documents,
            audit
        )
    }
}

fn durable_config_audit(registry: &ConfigRegistry) -> Result<Vec<ConfigAuditEntry>, DomainError> {
    let mut changes = Vec::<ConfigSnapshot>::new();
    for kind in ConfigKind::ALL {
        changes.extend(
            registry
                .history(kind, 1_000)?
                .into_iter()
                .filter(|snapshot| snapshot.parent_fingerprint.is_some()),
        );
    }
    changes.sort_by(|left, right| {
        (
            &left.activated_at_utc,
            left.kind,
            left.revision,
            &left.fingerprint,
        )
            .cmp(&(
                &right.activated_at_utc,
                right.kind,
                right.revision,
                &right.fingerprint,
            ))
    });
    Ok(changes
        .into_iter()
        .enumerate()
        .map(|(index, snapshot)| ConfigAuditEntry {
            revision: index as u64 + 1,
            kind: snapshot.kind,
            prior_fingerprint: snapshot.parent_fingerprint.unwrap_or_default(),
            active_fingerprint: snapshot.fingerprint,
            activated_at_utc: snapshot.activated_at_utc,
            actor: snapshot.actor,
            reload_class: snapshot.reload_class.token().to_owned(),
        })
        .collect())
}

#[derive(Debug)]
enum ValidatedConfig {
    FusionPolicy(FusionPolicy),
    Runtime(usize),
    StateMachine(StateMachine),
    MarketStates(SemanticStatePolicy),
    StrategyLab(StrategyLabConfig),
    PaperSimulation(ConfiguredPaperSimulation),
    Ingestion,
}

impl ValidatedConfig {
    fn fingerprint(&self, text: &str) -> String {
        config_fingerprint(text)
    }
}

#[derive(Debug)]
struct ConfigValidation {
    kind: ConfigKind,
    candidate: ValidatedConfig,
    affected_projection_count: usize,
    affected_state_count: usize,
}

impl ConfigValidation {
    fn to_json(&self, text: &str) -> String {
        let message = if self.kind.reload_class() == market_radar_config::ReloadClass::DrainRestart
        {
            "All semantic and safety checks passed. Activation is durable and takes effect after a controlled restart."
        } else {
            "All semantic and safety checks passed."
        };
        format!(
            concat!(
                "{{\"valid\":true,\"kind\":\"{}\",\"candidate_fingerprint\":\"{}\",",
                "\"affected_projection_count\":{},\"affected_state_count\":{},",
                "\"messages\":[\"{}\"]}}\n"
            ),
            self.kind.token(),
            self.candidate.fingerprint(text),
            self.affected_projection_count,
            self.affected_state_count,
            message
        )
    }
}

#[derive(Debug, Clone)]
struct ArchivePriceSeries {
    points: Vec<IntradayPoint>,
    pack: Option<ReplayPack>,
}

struct SimulationInputs {
    events: Vec<CanonicalEvent>,
    listing_by_entity: BTreeMap<String, String>,
    fingerprints: Fingerprints,
}

#[derive(Debug, Default)]
struct ProjectionCache {
    price_series: BTreeMap<String, ArchivePriceSeries>,
    paper_reports: BTreeMap<String, PaperSimulationReport>,
    market_dashboards: BTreeMap<String, String>,
}

impl ProjectionCache {
    fn insert_price_series(&mut self, key: String, series: ArchivePriceSeries) {
        if self.price_series.len() >= MAX_PROJECTION_CACHE_ENTRIES {
            self.price_series.clear();
        }
        self.price_series.insert(key, series);
    }

    fn insert_paper_report(&mut self, key: String, report: PaperSimulationReport) {
        if self.paper_reports.len() >= MAX_PROJECTION_CACHE_ENTRIES {
            self.paper_reports.clear();
        }
        self.paper_reports.insert(key, report);
    }

    fn insert_market_dashboard(&mut self, key: String, response: String) {
        if self.market_dashboards.len() >= MAX_PROJECTION_CACHE_ENTRIES {
            self.market_dashboards.clear();
        }
        self.market_dashboards.insert(key, response);
    }
}

#[derive(Debug, Clone)]
pub struct ApiState {
    events: Vec<CanonicalEvent>,
    fingerprints: Fingerprints,
    manifest_json: String,
    ml_lab_report_json: String,
    ml_data_factory: MlDataFactory,
    daily_ingestion: DailyIngestionCoordinator,
    session_operations: SessionOperations,
    archive: LocalArchive,
    config_registry: ConfigRegistry,
    projection_cache: Arc<RwLock<ProjectionCache>>,
    runtime: Arc<RwLock<RuntimeConfiguration>>,
    intake: FixtureIntake,
    intake_activity: Arc<RwLock<IntakeActivity>>,
    cdc: CdcSupervisor,
    market_session: FictionalMarketSession,
    connector_config: ConnectorSecretConfig,
    security_master_source: SecurityMasterSourceConfig,
    identity_resolution_policy: IdentityResolutionPolicy,
    security_master_ingestion: SecurityMasterIngestion,
    security_master: Arc<RwLock<SecurityMasterRuntime>>,
    security_master_refresh_started: Arc<AtomicBool>,
    local_credential_vault: MacOsKeychainVault,
    live_market: LiveMarketSupervisor,
    market_recorder: MarketSessionRecorder,
    repo_root: PathBuf,
    config_edits_enabled: bool,
}

#[derive(Debug, Clone)]
struct SecurityMasterRuntime {
    snapshots: Vec<SecurityMasterSnapshot>,
    fictional: bool,
    alpaca_refresh_state: &'static str,
    last_alpaca_refresh_at_utc: Option<Timestamp>,
    last_alpaca_error: Option<String>,
}

impl SecurityMasterRuntime {
    fn push_external(&mut self, snapshot: SecurityMasterSnapshot) {
        if self.fictional {
            self.snapshots.clear();
            self.fictional = false;
        }
        if !self
            .snapshots
            .iter()
            .any(|existing| existing.snapshot_id == snapshot.snapshot_id)
        {
            self.snapshots.push(snapshot);
            self.snapshots.sort_by(|left, right| {
                (&left.received_at_utc, &left.provider_id, &left.snapshot_id).cmp(&(
                    &right.received_at_utc,
                    &right.provider_id,
                    &right.snapshot_id,
                ))
            });
        }
    }

    fn latest_snapshots(&self) -> Vec<&SecurityMasterSnapshot> {
        let mut latest = BTreeMap::<&str, &SecurityMasterSnapshot>::new();
        for snapshot in &self.snapshots {
            let replace = latest
                .get(snapshot.provider_id.as_str())
                .is_none_or(|active| {
                    (&snapshot.received_at_utc, &snapshot.snapshot_id)
                        > (&active.received_at_utc, &active.snapshot_id)
                });
            if replace {
                latest.insert(&snapshot.provider_id, snapshot);
            }
        }
        latest.into_values().collect()
    }

    fn to_json(
        &self,
        query: &str,
        limit: usize,
        policy: &IdentityResolutionPolicy,
    ) -> Result<String, DomainError> {
        let active = self.latest_snapshots();
        if active.len() == 1 {
            return Ok(active[0].to_json(self.fictional, query, limit));
        }
        let normalized_query = query.trim().to_ascii_lowercase();
        let mut groups =
            BTreeMap::<String, Vec<(&SecurityMasterSnapshot, &SecurityMasterClaim)>>::new();
        for snapshot in &active {
            for claim in &snapshot.entries {
                groups
                    .entry(format!(
                        "{}|{}",
                        claim.symbol,
                        normalize_security_venue(&claim.exchange)
                    ))
                    .or_default()
                    .push((snapshot, claim));
            }
        }
        let total_entries = groups.len();
        let issuer_count = groups
            .values()
            .filter_map(|claims| select_security_claim(claims, &policy.provider_priority))
            .map(|(_, claim)| claim.issuer_id.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let exchange_count = groups
            .values()
            .filter_map(|claims| select_security_claim(claims, &policy.venue_provider_priority))
            .map(|(_, claim)| normalize_security_venue(&claim.exchange))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let mut returned = Vec::new();
        for claims in groups.values() {
            let Some((base_snapshot, base)) =
                select_security_claim(claims, &policy.provider_priority)
            else {
                continue;
            };
            let matches = normalized_query.is_empty()
                || base.symbol.to_ascii_lowercase().contains(&normalized_query)
                || claims.iter().any(|(_, claim)| {
                    claim
                        .company_name
                        .to_ascii_lowercase()
                        .contains(&normalized_query)
                        || claim.cik.contains(&normalized_query)
                        || claim
                            .asset_id
                            .to_ascii_lowercase()
                            .contains(&normalized_query)
                });
            if !matches || returned.len() >= limit.clamp(1, 250) {
                continue;
            }
            let providers = claims
                .iter()
                .map(|(snapshot, _)| snapshot.provider_id.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            let provider_json = providers
                .iter()
                .map(|provider| format!("\"{}\"", json_escape(provider)))
                .collect::<Vec<_>>()
                .join(",");
            let resolution = resolve_symbol_across_snapshots(
                &self.snapshots,
                &base.symbol,
                active
                    .iter()
                    .map(|snapshot| snapshot.received_at_utc.clone())
                    .max()
                    .unwrap_or_else(|| base_snapshot.received_at_utc.clone()),
                policy,
            )?;
            let field = |name: &str| {
                resolution
                    .field_projection
                    .as_ref()
                    .and_then(|projection| {
                        projection.fields.iter().find(|field| field.field == name)
                    })
                    .and_then(|field| field.selected_value.clone())
            };
            let selected_name = field("company_name").unwrap_or_else(|| base.company_name.clone());
            let selected_symbol = field("symbol").unwrap_or_else(|| base.symbol.clone());
            let selected_venue =
                field("venue").unwrap_or_else(|| normalize_security_venue(&base.exchange));
            let selected_class = field("security_type");
            let selected_status = field("status");
            let selected_tradable = field("tradable").and_then(|value| value.parse::<bool>().ok());
            let conflict_count = resolution
                .field_projection
                .as_ref()
                .map_or(0, |projection| projection.conflict_count);
            returned.push(format!(
                concat!(
                    "{{\"claim_id\":\"{}\",\"issuer_id\":\"{}\",",
                    "\"security_id\":\"{}\",\"listing_id\":\"{}\",",
                    "\"symbol_assignment_id\":\"{}\",\"cik\":{},",
                    "\"company_name\":\"{}\",\"symbol\":\"{}\",",
                    "\"exchange\":\"{}\",\"asset_id\":{},\"asset_class\":{},",
                    "\"asset_status\":{},\"tradable\":{},\"provider_id\":\"{}\",",
                    "\"source_claim_count\":{},\"providers\":[{}],\"conflict_count\":{},",
                    "\"truth_status\":\"policy-projected-provider-claims\",",
                    "\"provider_record_id\":\"{}\"}}"
                ),
                base.claim_id,
                json_escape(&base.issuer_id),
                json_escape(&base.security_id),
                json_escape(&base.listing_id),
                json_escape(&base.symbol_assignment_id),
                if base.cik.is_empty() {
                    "null".to_owned()
                } else {
                    format!("\"{}\"", base.cik)
                },
                json_escape(&selected_name),
                json_escape(&selected_symbol),
                json_escape(&selected_venue),
                optional_json_text(&base.asset_id),
                selected_class.as_ref().map_or_else(
                    || "null".to_owned(),
                    |value| format!("\"{}\"", json_escape(value))
                ),
                selected_status.as_ref().map_or_else(
                    || "null".to_owned(),
                    |value| format!("\"{}\"", json_escape(value))
                ),
                selected_tradable.map_or("null".to_owned(), |value| value.to_string()),
                json_escape(&base_snapshot.provider_id),
                claims.len(),
                provider_json,
                conflict_count,
                json_escape(&base.provider_record_id),
            ));
        }
        let snapshot_ids = active
            .iter()
            .map(|snapshot| snapshot.snapshot_id.as_str())
            .collect::<Vec<_>>();
        let snapshot_id = format!("sha256:{}", sha256_hex(&encode_fields(&snapshot_ids)));
        let received_at = active
            .iter()
            .map(|snapshot| snapshot.received_at_utc.clone())
            .max()
            .ok_or_else(|| DomainError("security-master runtime is empty".to_owned()))?;
        let computed_at = active
            .iter()
            .map(|snapshot| snapshot.computed_at_utc.clone())
            .max()
            .unwrap_or_else(|| received_at.clone());
        let sources = active
            .iter()
            .map(|snapshot| {
                format!(
                    concat!(
                        "{{\"provider_id\":\"{}\",\"source_url\":\"{}\",",
                        "\"snapshot_id\":\"{}\",\"received_at_utc\":\"{}\",",
                        "\"entry_count\":{}}}"
                    ),
                    json_escape(&snapshot.provider_id),
                    json_escape(&snapshot.source_url),
                    snapshot.snapshot_id,
                    snapshot.received_at_utc,
                    snapshot.entries.len(),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        Ok(format!(
            concat!(
                "{{\"mode\":\"multi-source-projection\",\"fictional\":false,",
                "\"snapshot_id\":\"{}\",\"provider_id\":\"market-radar-multi-source-projection\",",
                "\"source_url\":\"urn:market-radar:multi-source-security-master\",",
                "\"source_published_at_utc\":null,\"received_at_utc\":\"{}\",",
                "\"computed_at_utc\":\"{}\",\"raw_artifact_id\":\"{}\",",
                "\"receipt_id\":\"{}\",\"truth_status\":",
                "\"policy-projected-provider-claims-not-canonical-truth\",",
                "\"sources\":[{}],\"counts\":{{\"entries\":{},\"raw_claims\":{},",
                "\"providers\":{},\"historical_snapshots\":{},\"issuers\":{},",
                "\"exchanges\":{},\"semantic_duplicates\":{},\"returned\":{}}},",
                "\"entries\":[{}]}}\n"
            ),
            snapshot_id,
            received_at,
            computed_at,
            snapshot_id,
            snapshot_id,
            sources,
            total_entries,
            active
                .iter()
                .map(|snapshot| snapshot.entries.len())
                .sum::<usize>(),
            active.len(),
            self.snapshots.len(),
            issuer_count,
            exchange_count,
            active
                .iter()
                .map(|snapshot| snapshot.duplicate_claim_count)
                .sum::<usize>(),
            returned.len(),
            returned.join(","),
        ))
    }
}

fn normalize_security_venue(value: &str) -> String {
    match value.trim().to_ascii_uppercase().as_str() {
        "NYSE AMERICAN" | "AMEX" => "AMEX".to_owned(),
        "NYSE ARCA" | "NYSEARCA" | "ARCA" => "ARCA".to_owned(),
        "CBOE BZX" | "BATS" => "BATS".to_owned(),
        other => other.to_owned(),
    }
}

fn select_security_claim<'a>(
    claims: &'a [(&SecurityMasterSnapshot, &SecurityMasterClaim)],
    priority: &[String],
) -> Option<(&'a SecurityMasterSnapshot, &'a SecurityMasterClaim)> {
    claims.iter().copied().min_by_key(|(snapshot, _)| {
        priority
            .iter()
            .position(|provider| provider == &snapshot.provider_id)
            .unwrap_or(priority.len())
    })
}

fn optional_json_text(value: &str) -> String {
    if value.is_empty() {
        "null".to_owned()
    } else {
        format!("\"{}\"", json_escape(value))
    }
}

#[derive(Debug, Clone)]
struct IntakeRecord {
    status: &'static str,
    receipt_id: String,
    received_at_utc: Timestamp,
    source_id: String,
    knowledge_partition: String,
    raw_sha256: String,
    event_count: usize,
    semantic_duplicate_count: usize,
}

impl IntakeRecord {
    fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"status\":\"{}\",\"receipt_id\":\"{}\",",
                "\"received_at_utc\":\"{}\",\"source_id\":\"{}\",",
                "\"knowledge_partition\":\"{}\",\"raw_sha256\":\"{}\",",
                "\"event_count\":{},\"semantic_duplicate_count\":{}}}"
            ),
            self.status,
            self.receipt_id,
            self.received_at_utc,
            json_escape(&self.source_id),
            self.knowledge_partition,
            self.raw_sha256,
            self.event_count,
            self.semantic_duplicate_count
        )
    }
}

#[derive(Debug, Clone)]
struct IntakeActivity {
    stored_receipts: usize,
    quarantined_receipts: usize,
    inbox_event_records: usize,
    semantic_event_receipts: BTreeMap<String, usize>,
    recent: Vec<IntakeRecord>,
}

fn fictional_security_master(
    session: &FictionalMarketSession,
    source_url: &str,
) -> Result<SecurityMasterSnapshot, DomainError> {
    let timestamp = Timestamp::parse(&format!(
        "{}T{}Z",
        session.session_date, session.start_time_utc
    ))?;
    let entries = session
        .instruments
        .iter()
        .map(|instrument| {
            SecurityMasterClaim::fictional(
                instrument.issuer_id.clone(),
                instrument.security_id.clone(),
                instrument.listing_id.clone(),
                instrument.company_name.clone(),
                instrument.symbol.clone(),
                instrument.venue.clone(),
                source_url.to_owned(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    SecurityMasterSnapshot::new(
        SecurityMasterSnapshotMetadata {
            provider_id: "fictional-market-session".to_owned(),
            source_url: source_url.to_owned(),
            received_at_utc: timestamp.clone(),
            computed_at_utc: timestamp,
            raw_artifact_id: format!("sha256:{}", sha256_hex(source_url.as_bytes())),
            receipt_id: format!("sha256:{}", sha256_hex(session.session_date.as_bytes())),
            duplicate_claim_count: 0,
        },
        entries,
    )
}

fn valid_contact_email(value: &str) -> bool {
    value.len() <= 254
        && value.is_ascii()
        && !value.chars().any(char::is_whitespace)
        && value.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
}

fn fetch_sec_security_master(
    repo_root: &Path,
    config: &SecurityMasterSourceConfig,
    contact: &str,
) -> Result<Vec<u8>, DomainError> {
    let script = repo_root.join("scripts/fetch-sec-security-master.py");
    if !script.is_file() {
        return Err(DomainError(
            "the bounded SEC fetch helper is unavailable".to_owned(),
        ));
    }
    let mut child = Command::new("python3")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| DomainError("the SEC refresh helper could not start".to_owned()))?;
    let request = format!(
        concat!(
            "{{\"source_url\":\"{}\",\"contact\":\"{}\",",
            "\"timeout_seconds\":{},\"max_bytes\":{}}}"
        ),
        json_escape(&config.sec_source_url),
        json_escape(contact),
        config.sec_timeout_seconds,
        config.sec_max_bytes,
    );
    child
        .stdin
        .take()
        .ok_or_else(|| DomainError("the SEC refresh helper has no input pipe".to_owned()))?
        .write_all(request.as_bytes())?;
    let output = child
        .wait_with_output()
        .map_err(|_| DomainError("the SEC refresh helper did not complete".to_owned()))?;
    if !output.status.success() {
        return Err(DomainError(
            "SEC refresh failed; no provider claims were activated".to_owned(),
        ));
    }
    if output.stdout.is_empty() || output.stdout.len() > config.sec_max_bytes {
        return Err(DomainError(
            "SEC refresh returned an invalid payload size".to_owned(),
        ));
    }
    Ok(output.stdout)
}

fn write_private_field<W: Write>(writer: &mut W, value: &[u8]) -> Result<(), DomainError> {
    let length = u32::try_from(value.len())
        .map_err(|_| DomainError("private helper field is too large".to_owned()))?;
    writer.write_all(&length.to_be_bytes())?;
    writer.write_all(value)?;
    Ok(())
}

fn fetch_alpaca_assets(
    repo_root: &Path,
    config: &SecurityMasterSourceConfig,
    credentials: &AlpacaCredentialPair,
) -> Result<Vec<u8>, DomainError> {
    let script = repo_root.join("scripts/fetch-alpaca-assets.py");
    if !script.is_file() {
        return Err(DomainError(
            "the bounded Alpaca asset helper is unavailable".to_owned(),
        ));
    }
    let mut child = Command::new("python3")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| DomainError("the Alpaca asset helper could not start".to_owned()))?;
    let request = format!(
        concat!(
            "{{\"source_url\":\"{}\",\"timeout_seconds\":{},",
            "\"max_bytes\":{}}}"
        ),
        json_escape(&config.alpaca_source_url),
        config.alpaca_timeout_seconds,
        config.alpaca_max_bytes,
    );
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| DomainError("the Alpaca asset helper has no private input".to_owned()))?;
    write_private_field(
        &mut input,
        credentials
            .key_id_utf8()
            .map_err(|error| DomainError(error.to_string()))?
            .as_bytes(),
    )?;
    write_private_field(
        &mut input,
        credentials
            .secret_key_utf8()
            .map_err(|error| DomainError(error.to_string()))?
            .as_bytes(),
    )?;
    write_private_field(&mut input, request.as_bytes())?;
    drop(input);
    let output = child
        .wait_with_output()
        .map_err(|_| DomainError("the Alpaca asset helper did not complete".to_owned()))?;
    if !output.status.success() {
        return Err(DomainError(
            "Alpaca asset refresh failed; no provider claims were activated".to_owned(),
        ));
    }
    if output.stdout.is_empty() || output.stdout.len() > config.alpaca_max_bytes {
        return Err(DomainError(
            "Alpaca asset refresh returned an invalid payload size".to_owned(),
        ));
    }
    Ok(output.stdout)
}

impl IntakeActivity {
    fn summary_json(&self, enabled: bool, sealed_replay_events: usize) -> String {
        let recent = self
            .recent
            .iter()
            .rev()
            .map(IntakeRecord::to_json)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"enabled\":{},\"fictional_only\":true,",
                "\"stored_receipts\":{},\"quarantined_receipts\":{},",
                "\"inbox_event_records\":{},\"sealed_replay_events\":{},",
                "\"recent\":[{}]}}\n"
            ),
            enabled,
            self.stored_receipts,
            self.quarantined_receipts,
            self.inbox_event_records,
            sealed_replay_events,
            recent
        )
    }
}

impl ApiState {
    pub fn load(repo_root: &Path, archive_root: &Path) -> Result<Self, DomainError> {
        Self::load_with_config_edits(repo_root, archive_root, false)
    }

    pub fn load_with_config_edits(
        repo_root: &Path,
        archive_root: &Path,
        config_edits_enabled: bool,
    ) -> Result<Self, DomainError> {
        let connector_config =
            ConnectorSecretConfig::load(&repo_root.join("config/v2-connectors.conf"))
                .map_err(|error| DomainError(error.to_string()))?;
        let security_master_source = SecurityMasterSourceConfig::parse(&fs::read_to_string(
            repo_root.join("config/v2-security-master.conf"),
        )?)?;
        let identity_resolution_policy = IdentityResolutionPolicy::parse(&fs::read_to_string(
            repo_root.join("config/v2-identity-resolution.conf"),
        )?)?;
        let config = SliceConfig::load(repo_root)?;
        let ml_lab_report_json = load_ml_lab_report(repo_root)?;
        let archive = LocalArchive::new(archive_root)?;
        let ml_data_factory_config = MlDataFactoryConfig::parse(&fs::read_to_string(
            repo_root.join("config/v2-ml-data-factory.conf"),
        )?)?;
        let ml_data_factory = MlDataFactory::new(archive.clone(), ml_data_factory_config);
        let config_registry = ConfigRegistry::new(archive.root().join("runtime/config-registry"))?;
        let events = archive.read_event_tape(&archive.find_unique("events.mrtape")?)?;
        let machine_baseline = fs::read_to_string(repo_root.join("config/v2-state-machine.conf"))?;
        let fusion_baseline = fs::read_to_string(repo_root.join("config/v2-fusion-policy.conf"))?;
        let runtime_baseline = format!(
            "runtime_version=1.0.0\nmax_workers={}\n",
            config.limits.max_workers
        );
        let market_states_baseline =
            fs::read_to_string(repo_root.join("config/v2-market-states.conf"))?;
        let strategy_baseline = fs::read_to_string(repo_root.join("config/v2-strategy-lab.conf"))?;
        let paper_baseline = fs::read_to_string(repo_root.join("config/v2-paper-simulation.conf"))?;
        let ingestion_baseline = fs::read_to_string(repo_root.join("config/v2-ingestion.conf"))?;
        let machine_snapshot =
            config_registry.ensure_baseline(ConfigKind::StateMachine, &machine_baseline)?;
        let fusion_snapshot =
            config_registry.ensure_baseline(ConfigKind::FusionPolicy, &fusion_baseline)?;
        let runtime_snapshot =
            config_registry.ensure_baseline(ConfigKind::Runtime, &runtime_baseline)?;
        let market_states_snapshot =
            config_registry.ensure_baseline(ConfigKind::MarketStates, &market_states_baseline)?;
        let strategy_snapshot =
            config_registry.ensure_baseline(ConfigKind::StrategyLab, &strategy_baseline)?;
        let paper_snapshot =
            config_registry.ensure_baseline(ConfigKind::PaperSimulation, &paper_baseline)?;
        let ingestion_snapshot =
            config_registry.ensure_baseline(ConfigKind::Ingestion, &ingestion_baseline)?;
        let machine_text = machine_snapshot.text;
        let machine = StateMachine::parse(&machine_text)?;
        let fusion_policy_text = fusion_snapshot.text;
        let fusion_policy = FusionPolicy::parse(&fusion_policy_text)?;
        let max_workers = parse_runtime_workers(&runtime_snapshot.text)?;
        let semantic_state_policy = SemanticStatePolicy::parse(&market_states_snapshot.text)?;
        let strategy_lab = StrategyLabConfig::parse(&strategy_snapshot.text)?;
        let paper_simulation = ConfiguredPaperSimulation::parse(&paper_snapshot.text)?;
        let mut fingerprints = build_fingerprints(repo_root)?;
        fingerprints.insert_sha256(
            "state_machine",
            machine.fingerprint.trim_start_matches("sha256:"),
        );
        let effective_configuration = ConfigKind::ALL
            .iter()
            .map(|kind| {
                config_registry
                    .active(*kind)?
                    .map(|snapshot| snapshot.fingerprint)
                    .ok_or_else(|| {
                        DomainError(format!(
                            "active configuration is missing for {}",
                            kind.token()
                        ))
                    })
            })
            .collect::<Result<Vec<_>, DomainError>>()?;
        fingerprints.insert_sha256(
            "effective_configuration",
            sha256_hex(&encode_fields(
                &effective_configuration
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            )),
        );
        let machine_version = config_value(&machine_text, "state_machine_version")?;
        let intake = FixtureIntake::new(archive.clone(), config.limits, fingerprints.clone())?;
        let cdc_config = CdcConfig::parse(repo_root, &ingestion_snapshot.text)?;
        let market_session = cdc_config.market_session.clone().ok_or_else(|| {
            DomainError(
                "the configured source does not define a fictional market session".to_owned(),
            )
        })?;
        let security_master_repository = SecurityMasterRepository::new(archive.clone());
        let security_master_history = security_master_repository.load_history()?;
        let security_master_runtime = if security_master_history.is_empty() {
            SecurityMasterRuntime {
                snapshots: vec![fictional_security_master(
                    &market_session,
                    &cdc_config.source_url,
                )?],
                fictional: true,
                alpaca_refresh_state: "waiting-for-credentials",
                last_alpaca_refresh_at_utc: None,
                last_alpaca_error: None,
            }
        } else {
            let last_alpaca_refresh_at_utc = security_master_history
                .iter()
                .filter(|snapshot| snapshot.provider_id == "alpaca-paper-assets")
                .map(|snapshot| snapshot.received_at_utc.clone())
                .max();
            SecurityMasterRuntime {
                snapshots: security_master_history,
                fictional: false,
                alpaca_refresh_state: if last_alpaca_refresh_at_utc.is_some() {
                    "scheduled"
                } else {
                    "waiting-for-credentials"
                },
                last_alpaca_refresh_at_utc,
                last_alpaca_error: None,
            }
        };
        let security_master_ingestion = SecurityMasterIngestion::new(archive.clone());
        let daily_ingestion = DailyIngestionCoordinator::load(
            repo_root,
            archive.clone(),
            &security_master_runtime.snapshots,
        )?;
        let session_operations = SessionOperations::load(repo_root, archive.clone())?;
        let cdc = CdcSupervisor::new(
            cdc_config,
            archive.clone(),
            intake.clone(),
            fingerprints.clone(),
        )?;
        let mut semantic_event_receipts = events
            .iter()
            .map(|event| (event.event_id.clone(), event.receipt_ids.len()))
            .collect::<BTreeMap<_, _>>();
        for event in load_intake_events(archive.root())? {
            *semantic_event_receipts.entry(event.event_id).or_default() += event.receipt_ids.len();
        }
        let intake_activity = IntakeActivity {
            stored_receipts: count_files_with_extension(archive.root(), "receipts", "json")?,
            quarantined_receipts: count_files_with_extension(archive.root(), "quarantine", "json")?,
            inbox_event_records: count_files_with_extension(
                archive.root(),
                "intake-inbox",
                "mrevent",
            )?,
            semantic_event_receipts,
            recent: Vec::new(),
        };
        let audit = durable_config_audit(&config_registry)?;
        let revision = audit.len() as u64;
        let live_market = LiveMarketSupervisor::new(
            archive.clone(),
            repo_root.join("scripts/stream-alpaca-market-data.py"),
            repo_root.join("scripts/fetch-alpaca-market-history.py"),
            fingerprints.clone(),
        );
        let local_credential_vault = MacOsKeychainVault;
        let market_recorder = MarketSessionRecorder::load(
            repo_root,
            archive.clone(),
            live_market.clone(),
            local_credential_vault.clone(),
            daily_ingestion.clone(),
        )?;
        Ok(Self {
            events,
            fingerprints,
            manifest_json: fs::read_to_string(archive.find_unique("day-manifest.json")?)?,
            ml_lab_report_json,
            ml_data_factory,
            daily_ingestion,
            session_operations,
            archive,
            config_registry,
            projection_cache: Arc::new(RwLock::new(ProjectionCache::default())),
            runtime: Arc::new(RwLock::new(RuntimeConfiguration {
                machine,
                machine_text,
                machine_version,
                fusion_policy,
                fusion_policy_text,
                max_workers,
                semantic_state_policy,
                strategy_lab,
                paper_simulation,
                ingestion_text: ingestion_snapshot.text,
                revision,
                audit,
            })),
            intake,
            intake_activity: Arc::new(RwLock::new(intake_activity)),
            cdc,
            market_session,
            connector_config,
            security_master_source,
            identity_resolution_policy,
            security_master_ingestion,
            security_master: Arc::new(RwLock::new(security_master_runtime)),
            security_master_refresh_started: Arc::new(AtomicBool::new(false)),
            local_credential_vault,
            live_market,
            market_recorder,
            repo_root: repo_root.to_path_buf(),
            config_edits_enabled,
        })
    }

    pub fn run_automated_ingestion_cycle(&self) -> Result<CycleReport, DomainError> {
        if !self.config_edits_enabled {
            return Err(DomainError(
                "automated ingestion is disabled on the public read-only service".to_owned(),
            ));
        }
        self.cdc.run_cycle()
    }

    pub fn start_automated_ingestion(&self) -> Result<(), DomainError> {
        if self.config_edits_enabled {
            self.cdc.start()?;
            self.start_alpaca_asset_scheduler();
            self.market_recorder.start()?;
            self.start_daily_materialization_scheduler()?;
        }
        Ok(())
    }

    fn start_daily_materialization_scheduler(&self) -> Result<(), DomainError> {
        if !self.daily_ingestion.start_scheduler() {
            return Ok(());
        }
        let coordinator = self.daily_ingestion.clone();
        let factory = self.ml_data_factory.clone();
        let security_master = Arc::clone(&self.security_master);
        let identity_policy = self.identity_resolution_policy.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("market-radar-daily-materializer".to_owned())
            .spawn(move || {
                loop {
                    let pending = coordinator.pending_session();
                    let mut retry_delay = None;
                    match pending {
                        Ok(Some(session)) if session.replay_fingerprint.is_none() => {
                            if let Err(error) = coordinator.record_materialization(
                                &session,
                                None,
                                0,
                                0,
                                "no-observations",
                            ) {
                                coordinator.record_materialization_failure(&error.0);
                                retry_delay = Some(coordinator.retry_seconds());
                            }
                        }
                        Ok(Some(session)) => {
                            let snapshots = security_master
                                .read()
                                .map(|runtime| runtime.snapshots.clone())
                                .map_err(|_| {
                                    DomainError(
                                        "security-master runtime lock is poisoned".to_owned(),
                                    )
                                });
                            let result = snapshots.and_then(|snapshots| {
                                factory.materialize(&snapshots, &identity_policy)
                            });
                            match result {
                                Ok(result) => {
                                    if let Err(error) = coordinator.record_materialization(
                                        &session,
                                        Some(&result.materialization_id),
                                        result.inspection.counts.feature_rows,
                                        result.inspection.counts.matured_labels,
                                        "materialized",
                                    ) {
                                        coordinator.record_materialization_failure(&error.0);
                                        retry_delay = Some(coordinator.retry_seconds());
                                    }
                                }
                                Err(error) => {
                                    coordinator.record_materialization_failure(&error.0);
                                    retry_delay = Some(coordinator.retry_seconds());
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            coordinator.record_materialization_failure(&error.0);
                            retry_delay = Some(coordinator.retry_seconds());
                        }
                    }
                    std::thread::sleep(Duration::from_secs(
                        retry_delay.unwrap_or_else(|| u64::from(coordinator.poll_seconds())),
                    ));
                }
            })
        {
            self.daily_ingestion.reset_scheduler();
            return Err(DomainError(format!(
                "daily materialization scheduler could not start: {error}"
            )));
        }
        Ok(())
    }

    fn start_alpaca_asset_scheduler(&self) {
        if !self.security_master_source.alpaca_enabled
            || self
                .security_master_refresh_started
                .swap(true, Ordering::SeqCst)
        {
            return;
        }
        let repo_root = self.repo_root.clone();
        let config = self.security_master_source.clone();
        let vault = self.local_credential_vault.clone();
        let ingestion = self.security_master_ingestion.clone();
        let runtime = Arc::clone(&self.security_master);
        let daily_ingestion = self.daily_ingestion.clone();
        std::thread::spawn(move || {
            loop {
                let configured = vault.is_configured().unwrap_or(false);
                if !configured {
                    if let Ok(mut state) = runtime.write() {
                        state.alpaca_refresh_state = "waiting-for-credentials";
                        state.last_alpaca_error = None;
                    }
                    std::thread::sleep(Duration::from_secs(
                        u64::from(config.alpaca_retry_interval_minutes) * 60,
                    ));
                    continue;
                }
                if let Ok(mut state) = runtime.write() {
                    state.alpaca_refresh_state = "refreshing";
                    state.last_alpaca_error = None;
                }
                let result = vault
                    .load()
                    .map_err(|error| DomainError(error.to_string()))
                    .and_then(|credentials| fetch_alpaca_assets(&repo_root, &config, &credentials))
                    .and_then(|bytes| {
                        let received_at_utc = Timestamp::now_utc()?;
                        let outcome = ingestion.ingest(
                            &AlpacaAssetAdapter,
                            &bytes,
                            received_at_utc.clone(),
                        )?;
                        daily_ingestion.observe_identity_snapshot(&outcome.snapshot)?;
                        Ok((outcome.snapshot, received_at_utc))
                    });
                let succeeded = result.is_ok();
                if let Ok(mut state) = runtime.write() {
                    match result {
                        Ok((snapshot, received_at_utc)) => {
                            state.push_external(snapshot);
                            state.alpaca_refresh_state = "scheduled";
                            state.last_alpaca_refresh_at_utc = Some(received_at_utc);
                            state.last_alpaca_error = None;
                        }
                        Err(error) => {
                            state.alpaca_refresh_state = "retry-scheduled";
                            daily_ingestion.record_identity_refresh_failure(&error.0);
                            state.last_alpaca_error = Some(error.0);
                        }
                    }
                }
                let delay_seconds = if succeeded {
                    u64::from(config.alpaca_refresh_interval_hours) * 60 * 60
                } else {
                    u64::from(config.alpaca_retry_interval_minutes) * 60
                };
                std::thread::sleep(Duration::from_secs(delay_seconds));
            }
        });
    }

    #[must_use]
    pub fn route(&self, method: &str, target: &str) -> HttpResponse {
        self.route_with_body(method, target, "")
    }

    #[must_use]
    pub fn route_with_body(&self, method: &str, target: &str, body: &str) -> HttpResponse {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path == "/v1/config" {
            if method != "GET" {
                return HttpResponse::error(405, "GET is required for this endpoint");
            }
            return self.config_response();
        }
        if let Some(suffix) = path.strip_prefix("/v1/config/") {
            return self.route_config(method, suffix, query, body);
        }
        if path == "/v1/intake" {
            return self.route_intake(method, query, body);
        }
        if path == "/v1/security-master" {
            return self.route_security_master(method, query);
        }
        if path == "/v1/security-master/resolve" {
            return self.route_security_master_resolution(method, query);
        }
        if path == "/v1/security-master/refresh" {
            return self.route_security_master_refresh(method, body);
        }
        if path == "/v1/security-master/refresh/alpaca" {
            return self.route_alpaca_security_master_refresh(method);
        }
        if path == "/v1/live-market" {
            return self.route_live_market(method);
        }
        if path == "/v1/live-market/recorder" {
            return self.route_market_recorder(method, body);
        }
        if path == "/v1/daily-ingestion" {
            return self.route_daily_ingestion(method);
        }
        if path == "/v1/session-operations" {
            return self.route_session_operations(method);
        }
        if path == "/v1/live-market/credentials" {
            return self.route_live_market_credentials(method, body);
        }
        if path == "/v1/live-market/start" {
            return self.route_live_market_start(method, body);
        }
        if path == "/v1/live-market/stop" {
            return self.route_live_market_stop(method);
        }
        if path == "/v1/live-market/replay/publish" {
            return self.route_live_market_replay_publish(method);
        }
        if path == "/v1/live-market/replay" {
            return self.route_live_market_replay(method, query);
        }
        if path == "/v1/ml-data-factory" {
            return self.route_ml_data_factory(method);
        }
        if path == "/v1/ml-data-factory/materialize" {
            return self.route_ml_data_factory_materialize(method);
        }
        if path == "/v1/ingestion" {
            if method != "GET" {
                return HttpResponse::error(405, "GET is required for ingestion health");
            }
            return match self.cdc.summary_json(self.config_edits_enabled) {
                Ok(body) => HttpResponse::json(200, &body),
                Err(error) => HttpResponse::error(500, &error.0),
            };
        }
        if method != "GET" {
            return HttpResponse::json(405, "{\"error\":\"read-only API; GET required\"}\n");
        }
        match path {
            "/health" => HttpResponse::json(
                200,
                if self.config_edits_enabled {
                    "{\"status\":\"ok\",\"mode\":\"local-runtime-config-fictional-demo\"}\n"
                } else {
                    "{\"status\":\"ok\",\"mode\":\"read-only-fictional-demo\"}\n"
                },
            ),
            "/v1/manifest" => HttpResponse::json(200, &self.manifest_json),
            "/v1/connectors" => self.route_connectors(),
            "/v1/market-dashboard" => self.route_market_dashboard(),
            "/v1/market-replay" => self.route_market_replay(query),
            "/v1/paper-lab" => self.route_paper_lab(),
            "/v1/ml-lab" => HttpResponse::json(200, &self.ml_lab_report_json),
            "/v1/state" | "/v1/explanation" | "/v1/fusion" => self.route_temporal(path, query),
            _ => HttpResponse::json(404, "{\"error\":\"not found\"}\n"),
        }
    }

    fn route_security_master(&self, method: &str, query: &str) -> HttpResponse {
        if method != "GET" {
            return HttpResponse::error(405, "GET is required for the security master");
        }
        let parameters = match parse_query(query) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let search = parameters.get("q").map_or("", String::as_str);
        if search.len() > 128 || search.chars().any(char::is_control) {
            return HttpResponse::error(400, "security-master search is invalid");
        }
        let limit = match parameters.get("limit") {
            None => 25,
            Some(value) => match value.parse::<usize>() {
                Ok(value) if (1..=250).contains(&value) => value,
                _ => return HttpResponse::error(400, "limit must be between 1 and 250"),
            },
        };
        match self.security_master.read() {
            Ok(runtime) => match runtime.to_json(search, limit, &self.identity_resolution_policy) {
                Ok(body) => HttpResponse::json(200, &body),
                Err(error) => HttpResponse::error(500, &error.0),
            },
            Err(_) => HttpResponse::error(500, "security-master runtime lock is poisoned"),
        }
    }

    fn route_security_master_resolution(&self, method: &str, query: &str) -> HttpResponse {
        if method != "GET" {
            return HttpResponse::error(405, "GET is required for identity resolution");
        }
        let parameters = match parse_query(query) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let Some(symbol) = parameters.get("symbol") else {
            return HttpResponse::error(400, "symbol is required");
        };
        let knowledge_at_utc = match parameters.get("at") {
            Some(value) => match Timestamp::parse(value) {
                Ok(value) => value,
                Err(error) => return HttpResponse::error(400, &error.0),
            },
            None => match Timestamp::now_utc() {
                Ok(value) => value,
                Err(error) => return HttpResponse::error(500, &error.0),
            },
        };
        let runtime = match self.security_master.read() {
            Ok(value) => value,
            Err(_) => {
                return HttpResponse::error(500, "security-master runtime lock is poisoned");
            }
        };
        match resolve_symbol_across_snapshots(
            &runtime.snapshots,
            symbol,
            knowledge_at_utc,
            &self.identity_resolution_policy,
        ) {
            Ok(resolution) => HttpResponse::json(200, &format!("{}\n", resolution.to_json())),
            Err(error) => HttpResponse::error(400, &error.0),
        }
    }

    fn route_security_master_refresh(&self, method: &str, body: &str) -> HttpResponse {
        if method != "POST" {
            return HttpResponse::error(405, "POST is required for a security-master refresh");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "security-master refresh is disabled on the public read-only service",
            );
        }
        if !self.security_master_source.sec_enabled {
            return HttpResponse::error(403, "the SEC security-master source is disabled");
        }
        let contact = body.trim();
        if !valid_contact_email(contact) {
            return HttpResponse::error(400, "a valid SEC fair-access contact email is required");
        }
        let bytes =
            match fetch_sec_security_master(&self.repo_root, &self.security_master_source, contact)
            {
                Ok(value) => value,
                Err(error) => return HttpResponse::error(503, &error.0),
            };
        let received_at_utc = match Timestamp::now_utc() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let outcome = match self.security_master_ingestion.ingest(
            &SecCompanyTickerExchangeAdapter,
            &bytes,
            received_at_utc,
        ) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(422, &error.0),
        };
        match self.security_master.write() {
            Ok(mut runtime) => {
                runtime.push_external(outcome.snapshot);
                match runtime.to_json("", 25, &self.identity_resolution_policy) {
                    Ok(body) => HttpResponse::json(201, &body),
                    Err(error) => HttpResponse::error(500, &error.0),
                }
            }
            Err(_) => HttpResponse::error(500, "security-master runtime lock is poisoned"),
        }
    }

    fn route_alpaca_security_master_refresh(&self, method: &str) -> HttpResponse {
        if method != "POST" {
            return HttpResponse::error(405, "POST is required for an Alpaca asset refresh");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "Alpaca asset refresh is disabled on the public read-only service",
            );
        }
        if !self.security_master_source.alpaca_enabled {
            return HttpResponse::error(403, "the Alpaca asset source is disabled");
        }
        let credentials = match self.local_credential_vault.load() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(503, &error.to_string()),
        };
        let bytes = match fetch_alpaca_assets(
            &self.repo_root,
            &self.security_master_source,
            &credentials,
        ) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(503, &error.0),
        };
        let received_at_utc = match Timestamp::now_utc() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let outcome = match self.security_master_ingestion.ingest(
            &AlpacaAssetAdapter,
            &bytes,
            received_at_utc.clone(),
        ) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(422, &error.0),
        };
        if let Err(error) = self
            .daily_ingestion
            .observe_identity_snapshot(&outcome.snapshot)
        {
            return HttpResponse::error(500, &error.0);
        }
        match self.security_master.write() {
            Ok(mut runtime) => {
                runtime.push_external(outcome.snapshot);
                runtime.alpaca_refresh_state = "scheduled";
                runtime.last_alpaca_refresh_at_utc = Some(received_at_utc);
                runtime.last_alpaca_error = None;
                match runtime.to_json("", 25, &self.identity_resolution_policy) {
                    Ok(body) => HttpResponse::json(201, &body),
                    Err(error) => HttpResponse::error(500, &error.0),
                }
            }
            Err(_) => HttpResponse::error(500, "security-master runtime lock is poisoned"),
        }
    }

    fn route_connectors(&self) -> HttpResponse {
        let alpaca = match AlpacaMarketDataAdapter::new(&self.connector_config.alpaca_feed) {
            Ok(value) => value.descriptor(),
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let credentials_configured = if self.config_edits_enabled {
            match self.local_credential_vault.is_configured() {
                Ok(value) => value,
                Err(error) => return HttpResponse::error(500, &error.to_string()),
            }
        } else {
            false
        };
        let transport_state = if self.live_market.is_running() {
            "running"
        } else if credentials_configured {
            "ready"
        } else if self.connector_config.alpaca_enabled {
            "configured-not-started"
        } else if !self.config_edits_enabled {
            "disabled"
        } else {
            "credential-needed"
        };
        let (alpaca_refresh_state, last_alpaca_refresh_at_utc, last_alpaca_error) = match self
            .security_master
            .read()
        {
            Ok(runtime) => (
                runtime.alpaca_refresh_state,
                runtime
                    .last_alpaca_refresh_at_utc
                    .as_ref()
                    .map_or_else(|| "null".to_owned(), |value| format!("\"{value}\"")),
                runtime.last_alpaca_error.as_ref().map_or_else(
                    || "null".to_owned(),
                    |value| format!("\"{}\"", json_escape(value)),
                ),
            ),
            Err(_) => return HttpResponse::error(500, "security-master runtime lock is poisoned"),
        };
        HttpResponse::json(
            200,
            &format!(
                concat!(
                    "{{\"market_data\":{{\"provider_id\":\"{}\",",
                    "\"enabled\":{},\"deployment_enabled\":{},",
                    "\"local_start_permitted\":{},\"credentials_configured\":{},",
                    "\"credential_store\":\"macos-keychain\",",
                    "\"feed\":\"{}\",\"transport_state\":\"{}\",",
                    "\"channels\":[\"trade\",\"quote\",\"trading-status\"],",
                    "\"orders_permitted\":false}},",
                    "\"security_master\":{{\"provider_id\":",
                    "\"market-radar-multi-source-projection\",\"enabled\":{},",
                    "\"source_url\":\"{}\",\"refresh_interval_hours\":{},",
                    "\"providers\":[\"sec-edgar-company-tickers-exchange\",\"alpaca-paper-assets\"],",
                    "\"alpaca_enabled\":{},\"automatic_refresh_enabled\":{},",
                    "\"alpaca_source_url\":\"{}\",\"alpaca_refresh_interval_hours\":{},",
                    "\"alpaca_refresh_state\":\"{}\",\"last_alpaca_refresh_at_utc\":{},",
                    "\"last_alpaca_error\":{},\"orders_permitted\":false}}}}\n"
                ),
                alpaca.provider_id,
                self.connector_config.alpaca_enabled || self.live_market.is_running(),
                self.connector_config.alpaca_enabled,
                self.config_edits_enabled && MacOsKeychainVault::supported(),
                credentials_configured,
                json_escape(&self.connector_config.alpaca_feed),
                transport_state,
                self.security_master_source.sec_enabled,
                json_escape(&self.security_master_source.sec_source_url),
                self.security_master_source.sec_refresh_interval_hours,
                self.security_master_source.alpaca_enabled,
                self.config_edits_enabled && self.security_master_source.alpaca_enabled,
                json_escape(&self.security_master_source.alpaca_source_url),
                self.security_master_source.alpaca_refresh_interval_hours,
                alpaca_refresh_state,
                last_alpaca_refresh_at_utc,
                last_alpaca_error,
            ),
        )
    }

    fn route_live_market(&self, method: &str) -> HttpResponse {
        if method != "GET" {
            return HttpResponse::error(405, "GET is required for live market health");
        }
        let configured = if self.config_edits_enabled {
            match self.local_credential_vault.is_configured() {
                Ok(value) => value,
                Err(error) => return HttpResponse::error(500, &error.to_string()),
            }
        } else {
            false
        };
        match self.live_market.health_json(configured) {
            Ok(body) => HttpResponse::json(200, &body),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_market_recorder(&self, method: &str, body: &str) -> HttpResponse {
        if method == "PUT" {
            if !self.config_edits_enabled {
                return HttpResponse::error(
                    403,
                    "market recorder configuration is disabled on the public read-only service",
                );
            }
            if let Err(error) = self.market_recorder.update_config(body) {
                return HttpResponse::error(400, &error.0);
            }
        } else if method != "GET" {
            return HttpResponse::error(
                405,
                "GET or PUT is required for the market session recorder",
            );
        }
        let configured = self.config_edits_enabled
            && self.local_credential_vault.is_configured().unwrap_or(false);
        match self
            .market_recorder
            .health_json(configured, self.config_edits_enabled)
        {
            Ok(response) => HttpResponse::json(200, &response),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_daily_ingestion(&self, method: &str) -> HttpResponse {
        if method != "GET" {
            return HttpResponse::error(405, "GET is required for daily ingestion health");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "daily ingestion health is available only on the private local service",
            );
        }
        let symbols = match self.market_recorder.symbols() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        match self.daily_ingestion.health_json(&symbols, true) {
            Ok(body) => HttpResponse::json(200, &body),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_session_operations(&self, method: &str) -> HttpResponse {
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "session operations are available only on the private local service",
            );
        }
        if !matches!(method, "GET" | "POST") {
            return HttpResponse::error(
                405,
                "GET reads session operations and POST saves an immutable preflight",
            );
        }
        let input = match self.session_operations_input() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let response = if method == "POST" {
            self.session_operations.run_preflight(&input)
        } else {
            self.session_operations.status_json(&input)
        };
        match response {
            Ok(body) => HttpResponse::json(if method == "POST" { 201 } else { 200 }, &body),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn session_operations_input(&self) -> Result<SessionOperationsInput, DomainError> {
        let evaluated_at_utc = Timestamp::now_utc()?;
        let credentials_configured = self
            .local_credential_vault
            .is_configured()
            .map_err(|error| DomainError(error.to_string()))?;
        let recorder = self.market_recorder.operations_snapshot()?;
        let identity = self
            .daily_ingestion
            .identity_readiness(&recorder.symbols, &evaluated_at_utc)?;
        let live = self.live_market.operations_snapshot()?;
        let daily = self.daily_ingestion.operations_snapshot()?;
        let storage = self.archive.storage_tier_counts()?;
        let recorder_json = self
            .market_recorder
            .health_json(credentials_configured, true)?;
        let live_json = self.live_market.health_json(credentials_configured)?;
        let daily_json = self.daily_ingestion.health_json(&recorder.symbols, true)?;
        Ok(SessionOperationsInput {
            evaluated_at_utc,
            credentials_configured,
            identity,
            recorder,
            live,
            daily,
            storage,
            recorder_json,
            live_json,
            daily_json,
        })
    }

    fn route_live_market_credentials(&self, method: &str, body: &str) -> HttpResponse {
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "credential management is disabled on the public read-only service",
            );
        }
        if !MacOsKeychainVault::supported() {
            return HttpResponse::error(503, "the local credential vault requires macOS Keychain");
        }
        if self.live_market.is_running() {
            return HttpResponse::error(
                409,
                "stop the market observer before changing its credentials",
            );
        }
        match method {
            "POST" => {
                let pair = match AlpacaCredentialPair::parse_request(body) {
                    Ok(value) => value,
                    Err(error) => return HttpResponse::error(400, &error.to_string()),
                };
                if let Err(error) = self.local_credential_vault.store(&pair) {
                    return HttpResponse::error(500, &error.to_string());
                }
            }
            "DELETE" => {
                if let Err(error) = self.local_credential_vault.delete() {
                    return HttpResponse::error(500, &error.to_string());
                }
            }
            _ => {
                return HttpResponse::error(
                    405,
                    "POST or DELETE is required for local credentials",
                );
            }
        }
        match self.live_market.health_json(method == "POST") {
            Ok(response) => HttpResponse::json(200, &response),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_live_market_start(&self, method: &str, body: &str) -> HttpResponse {
        if method != "POST" {
            return HttpResponse::error(405, "POST is required to start market observation");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "live market observation is disabled on the public read-only service",
            );
        }
        let config = match LiveMarketConfig::parse(body) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let credentials = match self.local_credential_vault.load() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(409, &error.to_string()),
        };
        if let Err(error) = self.live_market.start(config, credentials) {
            return HttpResponse::error(409, &error.0);
        }
        match self.live_market.health_json(true) {
            Ok(response) => HttpResponse::json(201, &response),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_live_market_stop(&self, method: &str) -> HttpResponse {
        if method != "POST" {
            return HttpResponse::error(405, "POST is required to stop market observation");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "live market observation is disabled on the public read-only service",
            );
        }
        if let Err(error) = self.live_market.stop() {
            return HttpResponse::error(500, &error.0);
        }
        match self
            .live_market
            .health_json(self.local_credential_vault.is_configured().unwrap_or(false))
        {
            Ok(response) => HttpResponse::json(200, &response),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_live_market_replay_publish(&self, method: &str) -> HttpResponse {
        if method != "POST" {
            return HttpResponse::error(405, "POST is required to seal an external replay");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "external replay publication is disabled on the public read-only service",
            );
        }
        match self.live_market.publish_external_replay() {
            Ok(publication) => HttpResponse::json(201, &publication.to_json()),
            Err(error) if error.0.contains("stop the observer") => {
                HttpResponse::error(409, &error.0)
            }
            Err(error) if error.0.contains("no accepted") || error.0.contains("no observed") => {
                HttpResponse::error(422, &error.0)
            }
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_live_market_replay(&self, method: &str, query: &str) -> HttpResponse {
        if method != "GET" {
            return HttpResponse::error(405, "GET is required for external market replay");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "external market replay is private until redistribution policy is approved",
            );
        }
        let parameters = match parse_query(query) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let Some(symbol) = parameters.get("symbol") else {
            return HttpResponse::error(400, "symbol is required");
        };
        if symbol.is_empty()
            || symbol.len() > 15
            || !symbol.bytes().all(|byte| {
                byte.is_ascii_uppercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
            })
        {
            return HttpResponse::error(400, "symbol has an invalid identifier");
        }
        let limit = match parameters.get("limit") {
            None => 2_000,
            Some(value) => match value.parse::<usize>() {
                Ok(value) if (1..=10_000).contains(&value) => value,
                _ => return HttpResponse::error(400, "limit must be between 1 and 10000"),
            },
        };
        let subject = format!("listing:provider-projection:alpaca:{symbol}");
        let pack = match self.archive.read_latest_external_entity_replay_pack(
            "alpaca-market-data",
            &subject,
            "market-observation",
        ) {
            Ok(Some(value)) => value,
            Ok(None) => return HttpResponse::error(404, "no sealed replay exists for this symbol"),
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let mut grouped = BTreeMap::<(Timestamp, u64), Vec<&CanonicalEvent>>::new();
        for event in &pack.events {
            let at = event
                .occurred_at_utc
                .clone()
                .unwrap_or_else(|| event.first_seen_at_utc.clone());
            grouped
                .entry((at, event.source_sequence / 8))
                .or_default()
                .push(event);
        }
        let mut last_price = None::<String>;
        let mut bid_price = None::<String>;
        let mut ask_price = None::<String>;
        let mut trade_size = None::<String>;
        let mut bid_size = None::<String>;
        let mut ask_size = None::<String>;
        let mut market_status = None::<String>;
        let mut points = Vec::new();
        for ((event_time, sequence), events) in grouped {
            for event in &events {
                match event.measure.as_str() {
                    "last_price_usd" => last_price = Some(event.value.clone()),
                    "bid_price_usd" => bid_price = Some(event.value.clone()),
                    "ask_price_usd" => ask_price = Some(event.value.clone()),
                    "trade_size_shares" => trade_size = Some(event.value.clone()),
                    "bid_size_round_lots" => bid_size = Some(event.value.clone()),
                    "ask_size_round_lots" => ask_size = Some(event.value.clone()),
                    "market_status" => market_status = Some(event.value.clone()),
                    _ => {}
                }
            }
            let knowledge_time = events
                .iter()
                .map(|event| &event.first_seen_at_utc)
                .max()
                .unwrap_or(&event_time);
            let received_at = events
                .iter()
                .map(|event| &event.received_at_utc)
                .max()
                .unwrap_or(&event_time);
            let source_url = events.first().map_or("", |event| event.source_url.as_str());
            let receipt_id = events
                .iter()
                .flat_map(|event| event.receipt_ids.iter())
                .next()
                .map_or("", String::as_str);
            let event_ids = events
                .iter()
                .map(|event| format!("\"{}\"", event.event_id))
                .collect::<Vec<_>>()
                .join(",");
            points.push(format!(
                concat!(
                    "{{\"event_time_utc\":\"{}\",\"knowledge_time_utc\":\"{}\",",
                    "\"received_at_utc\":\"{}\",\"sequence\":{},",
                    "\"last_price\":{},\"bid_price\":{},\"ask_price\":{},",
                    "\"trade_size\":{},\"bid_size\":{},\"ask_size\":{},",
                    "\"market_status\":{},\"source_url\":\"{}\",",
                    "\"receipt_id\":\"{}\",\"event_ids\":[{}],",
                    "\"semantic_state\":\"unclassified-source-observation\",",
                    "\"truth_status\":\"external-source-observation\"}}"
                ),
                event_time,
                knowledge_time,
                received_at,
                sequence,
                json_numeric_option(last_price.as_deref()),
                json_numeric_option(bid_price.as_deref()),
                json_numeric_option(ask_price.as_deref()),
                json_numeric_option(trade_size.as_deref()),
                json_numeric_option(bid_size.as_deref()),
                json_numeric_option(ask_size.as_deref()),
                market_status.as_ref().map_or_else(
                    || "null".to_owned(),
                    |value| format!("\"{}\"", json_escape(value))
                ),
                json_escape(source_url),
                receipt_id,
                event_ids,
            ));
        }
        let total_points = points.len();
        let points = projection_indices(points.len(), limit)
            .into_iter()
            .map(|index| points[index].clone())
            .collect::<Vec<_>>()
            .join(",");
        HttpResponse::json(
            200,
            &format!(
                concat!(
                    "{{\"mode\":\"sealed-external-replay\",\"fictional\":false,",
                    "\"provider_id\":\"alpaca-market-data\",\"symbol\":\"{}\",",
                    "\"subject_id\":\"{}\",\"total_points\":{},\"points\":[{}],",
                    "\"storage\":{{\"compression\":\"mrlzss-v1\",",
                    "\"compressed_bytes\":{},\"uncompressed_bytes\":{},",
                    "\"content_fingerprint\":\"sha256:{}\"}},",
                    "\"truth_status\":\"sealed-external-source-observations-not-canonical-truth\",",
                    "\"orders_permitted\":false}}\n"
                ),
                symbol,
                subject,
                total_points,
                points,
                pack.object.byte_length,
                pack.uncompressed_byte_length,
                pack.content_sha256,
            ),
        )
    }

    fn route_ml_data_factory(&self, method: &str) -> HttpResponse {
        if method != "GET" {
            return HttpResponse::error(405, "GET is required for ML data factory status");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "external training data status is private until redistribution policy is approved",
            );
        }
        let runtime = match self.security_master.read() {
            Ok(value) => value,
            Err(_) => {
                return HttpResponse::error(500, "security-master runtime lock is poisoned");
            }
        };
        match self
            .ml_data_factory
            .inspect(&runtime.snapshots, &self.identity_resolution_policy)
        {
            Ok(inspection) => HttpResponse::json(200, &inspection.to_json(true)),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_ml_data_factory_materialize(&self, method: &str) -> HttpResponse {
        if method != "POST" {
            return HttpResponse::error(405, "POST is required to materialize training data");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(
                403,
                "external training data materialization is disabled on the public service",
            );
        }
        let runtime = match self.security_master.read() {
            Ok(value) => value,
            Err(_) => {
                return HttpResponse::error(500, "security-master runtime lock is poisoned");
            }
        };
        match self
            .ml_data_factory
            .materialize(&runtime.snapshots, &self.identity_resolution_policy)
        {
            Ok(result) => HttpResponse::json(201, &result.to_json()),
            Err(error) if error.0.contains("no sealed external replay") => {
                HttpResponse::error(422, &error.0)
            }
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_intake(&self, method: &str, query: &str, body: &str) -> HttpResponse {
        if method == "GET" {
            return match self.intake_activity.read() {
                Ok(activity) => HttpResponse::json(
                    200,
                    &activity.summary_json(self.config_edits_enabled, self.events.len()),
                ),
                Err(_) => HttpResponse::error(500, "intake activity lock is poisoned"),
            };
        }
        if method != "POST" {
            return HttpResponse::error(405, "GET or POST is required for intake");
        }
        if !self.config_edits_enabled {
            return HttpResponse::error(403, "intake is disabled on the public read-only service");
        }
        if body.is_empty() {
            return HttpResponse::error(400, "intake payload is empty");
        }
        if body.len() > MAX_INTAKE_BYTES {
            return HttpResponse::error(413, "intake payload exceeds the 1 MiB limit");
        }
        let parameters = match parse_query(query) {
            Ok(parameters) => parameters,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let connector_id = match required_safe_identifier(&parameters, "connector_id") {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let source_id = match required_safe_identifier(&parameters, "source_id") {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let Some(source_url) = parameters.get("source_url") else {
            return HttpResponse::error(400, "source_url is required");
        };
        if source_url.len() > 2_048 {
            return HttpResponse::error(400, "source_url exceeds the 2,048 character limit");
        }
        let received_at_utc = match Timestamp::now_utc() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let counter = INTAKE_REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let request_id = format!(
            "ui-{}",
            sha256_hex(&encode_fields(&[
                received_at_utc.as_str(),
                &counter.to_string(),
                &std::process::id().to_string(),
                connector_id,
                source_id,
                source_url,
                body,
            ]))
        );
        let request = IntakeRequest {
            request_id,
            connector_id: connector_id.to_owned(),
            source_id: source_id.to_owned(),
            source_url: source_url.to_owned(),
            path: PathBuf::new(),
            received_at_utc,
        };
        let outcome = match self.intake.ingest_bytes(&request, body.as_bytes()) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        self.record_intake(outcome)
    }

    fn record_intake(&self, outcome: IngestionOutcome) -> HttpResponse {
        let mut activity = match self.intake_activity.write() {
            Ok(value) => value,
            Err(_) => return HttpResponse::error(500, "intake activity lock is poisoned"),
        };
        let semantic_duplicate_count = outcome
            .events
            .iter()
            .filter(|event| {
                activity
                    .semantic_event_receipts
                    .contains_key(&event.event_id)
            })
            .count();
        for event in &outcome.events {
            *activity
                .semantic_event_receipts
                .entry(event.event_id.clone())
                .or_default() += 1;
        }
        activity.stored_receipts += 1;
        activity.inbox_event_records += outcome.events.len();
        if outcome.quarantined {
            activity.quarantined_receipts += 1;
        }
        let status = if outcome.quarantined {
            "quarantined"
        } else {
            "accepted"
        };
        let record = IntakeRecord {
            status,
            receipt_id: outcome.receipt.receipt_id.clone(),
            received_at_utc: outcome.receipt.received_at_utc.clone(),
            source_id: outcome.receipt.source_id.clone(),
            knowledge_partition: format!(
                "knowledge_date={}",
                outcome.receipt.received_at_utc.date()
            ),
            raw_sha256: outcome.raw_object.sha256.clone(),
            event_count: outcome.events.len(),
            semantic_duplicate_count,
        };
        activity.recent.push(record.clone());
        if activity.recent.len() > MAX_RECENT_INTAKES {
            activity.recent.remove(0);
        }
        let event_ids = outcome
            .events
            .iter()
            .map(|event| format!("\"{}\"", event.event_id))
            .collect::<Vec<_>>()
            .join(",");
        let quality = outcome.quality_report.to_json();
        let message = if outcome.quarantined {
            "Raw bytes and receipt were preserved; the observation was quarantined and cannot enter replay."
        } else {
            "Receipt, raw bytes, quality evidence, semantic reports, and canonical inbox records were stored. The sealed replay is unchanged pending review and publish."
        };
        HttpResponse::json(
            201,
            &format!(
                concat!(
                    "{{\"status\":\"{}\",\"fictional\":true,\"receipt\":{},",
                    "\"storage\":{{\"knowledge_partition\":\"{}\",",
                    "\"raw_uri\":\"{}\",\"raw_sha256\":\"{}\",\"byte_length\":{}}},",
                    "\"quality\":{},\"semantics\":{{\"conforms\":{},",
                    "\"report_count\":{},\"event_ids\":[{}]}},",
                    "\"deduplication\":{{\"semantic_duplicate_count\":{},",
                    "\"new_semantic_event_count\":{}}},",
                    "\"sealed_replay_updated\":false,\"message\":\"{}\"}}\n"
                ),
                status,
                outcome.receipt.to_json().trim(),
                record.knowledge_partition,
                json_escape(&outcome.raw_object.uri()),
                outcome.raw_object.sha256,
                outcome.raw_object.byte_length,
                quality.trim(),
                !outcome.quarantined,
                outcome.semantic_reports.len(),
                event_ids,
                semantic_duplicate_count,
                outcome
                    .events
                    .len()
                    .saturating_sub(semantic_duplicate_count),
                message
            ),
        )
    }

    fn route_config(&self, method: &str, suffix: &str, query: &str, body: &str) -> HttpResponse {
        if !self.config_edits_enabled {
            return HttpResponse::error(403, "runtime configuration editing is disabled");
        }
        if body.len() > MAX_CONFIG_BYTES {
            return HttpResponse::error(413, "configuration exceeds the 16 KiB limit");
        }
        let (kind_token, validate_only) = suffix
            .strip_suffix("/validate")
            .map_or((suffix, false), |value| (value, true));
        let Some(kind) = ConfigKind::parse(kind_token) else {
            return HttpResponse::error(404, "unknown configuration kind");
        };
        if validate_only {
            if method != "POST" {
                return HttpResponse::error(405, "POST is required for validation");
            }
            return match self.validate_config(kind, body) {
                Ok(validation) => HttpResponse::json(200, &validation.to_json(body)),
                Err(error) => {
                    HttpResponse::json(200, &invalid_validation_json(kind, body, &error.0))
                }
            };
        }
        if method != "PUT" {
            return HttpResponse::error(405, "PUT is required for activation");
        }
        let parameters = match parse_query(query) {
            Ok(parameters) => parameters,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let Some(base) = parameters.get("base") else {
            return HttpResponse::error(400, "base fingerprint is required");
        };
        if let Some(client_time) = parameters.get("at")
            && let Err(error) = Timestamp::parse(client_time)
        {
            return HttpResponse::error(400, &error.0);
        }
        let validation = match self.validate_config(kind, body) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(422, &error.0),
        };
        self.activate_config(validation, body, base)
    }

    fn config_response(&self) -> HttpResponse {
        let documents = ConfigKind::ALL
            .iter()
            .map(|kind| self.config_registry.active(*kind))
            .collect::<Result<Vec<_>, _>>();
        let documents = match documents {
            Ok(documents) => documents
                .into_iter()
                .flatten()
                .map(|snapshot| snapshot.to_json())
                .collect::<Vec<_>>()
                .join(","),
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        match self.runtime.read() {
            Ok(runtime) => {
                let pending_restart = self
                    .config_registry
                    .active(ConfigKind::Ingestion)
                    .ok()
                    .flatten()
                    .is_some_and(|snapshot| snapshot.text != runtime.ingestion_text);
                HttpResponse::json(
                    200,
                    &runtime.to_json(self.config_edits_enabled, &documents, pending_restart),
                )
            }
            Err(_) => HttpResponse::error(500, "runtime configuration lock is poisoned"),
        }
    }

    fn validate_config(
        &self,
        kind: ConfigKind,
        text: &str,
    ) -> Result<ConfigValidation, DomainError> {
        if text.is_empty() {
            return Err(DomainError("configuration is empty".to_owned()));
        }
        if text.len() > MAX_CONFIG_BYTES {
            return Err(DomainError(
                "configuration exceeds the 16 KiB limit".to_owned(),
            ));
        }
        let runtime = self
            .runtime
            .read()
            .map_err(|_| DomainError("runtime configuration lock is poisoned".to_owned()))?;
        let cutoff = self.latest_knowledge_time()?;
        match kind {
            ConfigKind::FusionPolicy => {
                let policy = FusionPolicy::parse(text)?;
                let projections =
                    fuse_parallel(&self.events, &policy, &cutoff, runtime.max_workers)?;
                Ok(ConfigValidation {
                    kind,
                    candidate: ValidatedConfig::FusionPolicy(policy),
                    affected_projection_count: projections.len(),
                    affected_state_count: 0,
                })
            }
            ConfigKind::Runtime => {
                let max_workers = parse_runtime_workers(text)?;
                replay_parallel(
                    &self.events,
                    &runtime.machine,
                    &self.fingerprints,
                    &cutoff,
                    max_workers,
                )?;
                fuse_parallel(&self.events, &runtime.fusion_policy, &cutoff, max_workers)?;
                Ok(ConfigValidation {
                    kind,
                    candidate: ValidatedConfig::Runtime(max_workers),
                    affected_projection_count: 0,
                    affected_state_count: 0,
                })
            }
            ConfigKind::StateMachine => {
                let machine = StateMachine::parse(text)?;
                let replay = replay_parallel(
                    &self.events,
                    &machine,
                    &self.fingerprints,
                    &cutoff,
                    runtime.max_workers,
                )?;
                Ok(ConfigValidation {
                    kind,
                    candidate: ValidatedConfig::StateMachine(machine),
                    affected_projection_count: 0,
                    affected_state_count: replay.states.len(),
                })
            }
            ConfigKind::MarketStates => {
                let policy = SemanticStatePolicy::parse(text)?;
                let mut affected_state_count = 0;
                for instrument in &self.market_session.instruments {
                    affected_state_count += self
                        .archive_price_events(&instrument.issuer_id, &policy)?
                        .points
                        .len();
                }
                Ok(ConfigValidation {
                    kind,
                    candidate: ValidatedConfig::MarketStates(policy),
                    affected_projection_count: self.market_session.instruments.len(),
                    affected_state_count,
                })
            }
            ConfigKind::StrategyLab => {
                let strategy = StrategyLabConfig::parse(text)?;
                let inputs = self.simulation_inputs()?;
                let report = run_strategy_lab_configured(
                    &inputs.events,
                    &inputs.listing_by_entity,
                    strategy.clone(),
                    runtime.paper_simulation.clone(),
                    &inputs.fingerprints,
                )?;
                Ok(ConfigValidation {
                    kind,
                    candidate: ValidatedConfig::StrategyLab(strategy),
                    affected_projection_count: report.actions.len() + report.fills.len(),
                    affected_state_count: 0,
                })
            }
            ConfigKind::PaperSimulation => {
                let paper = ConfiguredPaperSimulation::parse(text)?;
                let inputs = self.simulation_inputs()?;
                let report = run_strategy_lab_configured(
                    &inputs.events,
                    &inputs.listing_by_entity,
                    runtime.strategy_lab.clone(),
                    paper.clone(),
                    &inputs.fingerprints,
                )?;
                Ok(ConfigValidation {
                    kind,
                    candidate: ValidatedConfig::PaperSimulation(paper),
                    affected_projection_count: report.actions.len() + report.fills.len(),
                    affected_state_count: 0,
                })
            }
            ConfigKind::Ingestion => {
                CdcConfig::parse(&self.repo_root, text)?;
                Ok(ConfigValidation {
                    kind,
                    candidate: ValidatedConfig::Ingestion,
                    affected_projection_count: 0,
                    affected_state_count: 0,
                })
            }
        }
    }

    fn activate_config(
        &self,
        validation: ConfigValidation,
        text: &str,
        base: &str,
    ) -> HttpResponse {
        let mut runtime = match self.runtime.write() {
            Ok(value) => value,
            Err(_) => return HttpResponse::error(500, "runtime configuration lock is poisoned"),
        };
        let registered = match self.config_registry.active(validation.kind) {
            Ok(Some(value)) => value,
            Ok(None) => return HttpResponse::error(500, "configuration baseline is missing"),
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let current = match validation.kind {
            ConfigKind::FusionPolicy => runtime.fusion_policy.policy_id.clone(),
            ConfigKind::Runtime => runtime.runtime_fingerprint(),
            ConfigKind::StateMachine => runtime.machine.fingerprint.clone(),
            ConfigKind::MarketStates => runtime.semantic_state_policy.fingerprint.clone(),
            ConfigKind::StrategyLab => runtime.strategy_lab.fingerprint.clone(),
            ConfigKind::PaperSimulation => runtime.paper_simulation.config_fingerprint.clone(),
            ConfigKind::Ingestion => registered.fingerprint.clone(),
        };
        if current != base {
            return HttpResponse::error(
                409,
                "configuration changed after review; reload and review again",
            );
        }
        let activated = match self.config_registry.activate(
            validation.kind,
            text,
            &registered.fingerprint,
            "local-admin-ui",
        ) {
            Ok(value) => value,
            Err(error) if error.0.contains("changed after review") => {
                return HttpResponse::error(409, &error.0);
            }
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        if activated.fingerprint == registered.fingerprint {
            drop(runtime);
            return self.config_response();
        }
        match validation.candidate {
            ValidatedConfig::FusionPolicy(policy) => {
                runtime.fusion_policy = policy;
                runtime.fusion_policy_text = text.to_owned();
            }
            ValidatedConfig::Runtime(max_workers) => runtime.max_workers = max_workers,
            ValidatedConfig::StateMachine(machine) => {
                runtime.machine_version = match config_value(text, "state_machine_version") {
                    Ok(value) => value,
                    Err(error) => return HttpResponse::error(422, &error.0),
                };
                runtime.machine = machine;
                runtime.machine_text = text.to_owned();
            }
            ValidatedConfig::MarketStates(policy) => runtime.semantic_state_policy = policy,
            ValidatedConfig::StrategyLab(strategy) => runtime.strategy_lab = strategy,
            ValidatedConfig::PaperSimulation(paper) => runtime.paper_simulation = paper,
            ValidatedConfig::Ingestion => {}
        }
        runtime.revision += 1;
        let revision = runtime.revision;
        runtime.audit.push(ConfigAuditEntry {
            revision,
            kind: validation.kind,
            prior_fingerprint: activated.parent_fingerprint.unwrap_or(current),
            active_fingerprint: activated.fingerprint,
            activated_at_utc: activated.activated_at_utc,
            actor: activated.actor,
            reload_class: activated.reload_class.token().to_owned(),
        });
        drop(runtime);
        self.config_response()
    }

    fn latest_knowledge_time(&self) -> Result<Timestamp, DomainError> {
        self.events
            .iter()
            .map(|event| &event.first_seen_at_utc)
            .max()
            .cloned()
            .ok_or_else(|| DomainError("event tape is empty".to_owned()))
    }

    fn archive_price_events(
        &self,
        entity: &str,
        policy: &SemanticStatePolicy,
    ) -> Result<ArchivePriceSeries, DomainError> {
        let version = self
            .archive
            .latest_entity_replay_content_fingerprint(entity, "market-observation")?;
        let cache_key = version
            .as_ref()
            .map(|version| format!("{entity}|{version}|{}", policy.fingerprint));
        if let Some(key) = &cache_key
            && let Some(series) = self
                .projection_cache
                .read()
                .map_err(|_| DomainError("projection cache lock is poisoned".to_owned()))?
                .price_series
                .get(key)
                .cloned()
        {
            return Ok(series);
        }
        let pack = self
            .archive
            .read_latest_entity_replay_pack(entity, "market-observation")?;
        let events = if let Some(value) = &pack {
            value.events.clone()
        } else {
            let intake = self.archive.read_intake_events()?;
            if intake.is_empty() {
                self.events.clone()
            } else {
                intake
            }
        };
        let points = project_intraday_points(&events, entity, policy);
        let series = ArchivePriceSeries { points, pack };
        if let Some(key) = cache_key {
            self.projection_cache
                .write()
                .map_err(|_| DomainError("projection cache lock is poisoned".to_owned()))?
                .insert_price_series(key, series.clone());
        }
        Ok(series)
    }

    fn route_market_replay(&self, query: &str) -> HttpResponse {
        let parameters = match parse_query(query) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let Some(entity) = parameters.get("entity") else {
            return HttpResponse::error(400, "entity is required");
        };
        if entity.is_empty()
            || entity.len() > 128
            || !entity.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'-' | b'_' | b'.')
            })
        {
            return HttpResponse::error(400, "entity has an invalid identifier");
        }
        let Some(instrument) = self.instrument_by_entity(entity) else {
            return HttpResponse::error(404, "entity is not part of the bounded fictional replay");
        };
        let limit = match parameters.get("limit") {
            None => DEFAULT_REPLAY_POINTS,
            Some(value) => match value.parse::<usize>() {
                Ok(value) if (1..=MAX_REPLAY_POINTS).contains(&value) => value,
                _ => return HttpResponse::error(400, "limit must be between 1 and 10000"),
            },
        };
        let policy = match self.runtime.read() {
            Ok(runtime) => runtime.semantic_state_policy.clone(),
            Err(_) => return HttpResponse::error(500, "runtime configuration lock is poisoned"),
        };
        let series = match self.archive_price_events(entity, &policy) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let prices = series.points;
        let pack = series.pack;
        if prices.is_empty() {
            return HttpResponse::error(404, "entity has no archived price observations");
        }
        let indices = projection_indices(prices.len(), limit);
        let points = indices
            .iter()
            .map(|index| {
                let point = &prices[*index];
                let event = &point.price_event;
                let receipt_id = event.receipt_ids.iter().next().map_or("", String::as_str);
                let conditions = point
                    .conditions
                    .iter()
                    .map(|value| format!("\"{}\"", json_escape(value)))
                    .collect::<Vec<_>>()
                    .join(",");
                let evidence = point
                    .evidence_event_ids
                    .iter()
                    .map(|value| format!("\"{}\"", json_escape(value)))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    concat!(
                        "{{\"knowledge_time_utc\":\"{}\",\"source_event_time_utc\":{},",
                        "\"received_at_utc\":\"{}\",\"sequence\":{},\"price\":{},",
                        "\"bid_price\":{},\"ask_price\":{},\"volume\":{},",
                        "\"market_status\":\"{}\",\"session_state\":\"{}\",",
                        "\"semantic_state\":\"{}\",\"conditions\":[{}],",
                        "\"transition\":{{\"status\":\"{}\",",
                        "\"previous_state\":{},\"candidate_state\":\"{}\"}},",
                        "\"state_reason\":\"{}\",",
                        "\"metrics\":{{\"trend_basis_points\":{},",
                        "\"volatility_basis_points\":{},\"spread_basis_points\":{}}},",
                        "\"state_lineage\":{{\"policy_fingerprint\":\"{}\",",
                        "\"evidence_event_ids\":[{}]}},",
                        "\"event_id\":\"{}\",\"receipt_id\":\"{}\",",
                        "\"source_url\":\"{}\"}}"
                    ),
                    event.first_seen_at_utc,
                    optional_timestamp_json(event.occurred_at_utc.as_ref()),
                    event.received_at_utc,
                    event.source_sequence,
                    micros_as_decimal(point.price_micros),
                    optional_money_json(point.bid_micros),
                    optional_money_json(point.ask_micros),
                    point
                        .volume
                        .map_or_else(|| "null".to_owned(), |value| value.to_string()),
                    json_escape(&point.market_status),
                    json_escape(&point.session_state),
                    json_escape(&point.semantic_state),
                    conditions,
                    json_escape(&point.transition_status),
                    point.previous_semantic_state.as_ref().map_or_else(
                        || "null".to_owned(),
                        |value| format!("\"{}\"", json_escape(value)),
                    ),
                    json_escape(&point.candidate_semantic_state),
                    json_escape(&point.reason),
                    point.trend_basis_points,
                    point.volatility_basis_points,
                    point
                        .spread_basis_points
                        .map_or_else(|| "null".to_owned(), |value| value.to_string()),
                    policy.fingerprint,
                    evidence,
                    event.event_id,
                    receipt_id,
                    json_escape(&event.source_url)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let (compression, compressed_bytes, uncompressed_bytes, saved_bytes, content_sha256) =
            pack.as_ref().map_or_else(
                || ("none", 0, 0, 0, String::new()),
                |value| {
                    (
                        "mrlzss-v1",
                        value.object.byte_length,
                        value.uncompressed_byte_length,
                        value.saved_bytes(),
                        format!("sha256:{}", value.content_sha256),
                    )
                },
            );
        let first = &prices[0].price_event.first_seen_at_utc;
        let last = &prices[prices.len() - 1].price_event.first_seen_at_utc;
        HttpResponse::json(
            200,
            &format!(
                concat!(
                    "{{\"mode\":\"archive-replay\",\"fictional\":true,",
                    "\"subject_id\":\"{}\",\"symbol\":\"{}\",",
                    "\"company_name\":\"{}\",",
                    "\"security_name\":\"{}\",",
                    "\"venue\":\"{}\",\"sector\":\"{}\",\"industry\":\"{}\",",
                    "\"available_start_utc\":\"{}\",\"available_end_utc\":\"{}\",",
                    "\"source\":{{\"name\":\"Spoofed live feed\",",
                    "\"coverage\":\"Local fictional session; not exchange data\",",
                    "\"external\":false}},",
                    "\"storage\":{{\"tier\":\"warm\",\"format\":\"mrtape-v1\",",
                    "\"compression\":\"{}\",\"compressed_bytes\":{},",
                    "\"uncompressed_bytes\":{},\"saved_bytes\":{},",
                    "\"content_fingerprint\":\"{}\"}},",
                    "\"projection\":{{\"total_points\":{},\"returned_points\":{},",
                    "\"downsampled\":{}}},\"points\":[{}]}}\n"
                ),
                json_escape(entity),
                json_escape(&instrument.symbol),
                json_escape(&instrument.company_name),
                json_escape(&instrument.security_name),
                json_escape(&instrument.venue),
                json_escape(&instrument.sector),
                json_escape(&instrument.industry),
                first,
                last,
                compression,
                compressed_bytes,
                uncompressed_bytes,
                saved_bytes,
                content_sha256,
                prices.len(),
                indices.len(),
                indices.len() < prices.len(),
                points
            ),
        )
    }

    fn route_market_dashboard(&self) -> HttpResponse {
        let policy = match self.runtime.read() {
            Ok(runtime) => runtime.semantic_state_policy.clone(),
            Err(_) => return HttpResponse::error(500, "runtime configuration lock is poisoned"),
        };
        let cache_key = format!(
            "generation={}|{}",
            self.cdc.canonical_event_generation(),
            policy.fingerprint
        );
        if let Some(body) = self
            .projection_cache
            .read()
            .ok()
            .and_then(|cache| cache.market_dashboards.get(&cache_key).cloned())
        {
            return HttpResponse::json(200, &body);
        }
        let mut instruments_json = Vec::new();
        let mut sequence = 0_u64;
        for instrument in &self.market_session.instruments {
            let points = match self.archive_price_events(&instrument.issuer_id, &policy) {
                Ok(value) => value.points,
                Err(error) => return HttpResponse::error(500, &error.0),
            };
            let Some(latest) = points.last() else {
                continue;
            };
            sequence = sequence.max(latest.price_event.source_sequence);
            let first_price = points
                .first()
                .map_or(latest.price_micros, |point| point.price_micros);
            let change_percent = if first_price == 0 {
                0.0
            } else {
                (latest.price_micros as f64 - first_price as f64) / first_price as f64 * 100.0
            };
            let sparkline = points
                .iter()
                .rev()
                .take(120)
                .map(|point| micros_as_decimal(point.price_micros))
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(",");
            instruments_json.push(format!(
                concat!(
                    "{{\"issuer_id\":\"{}\",\"security_id\":\"{}\",",
                    "\"listing_id\":\"{}\",\"symbol\":\"{}\",",
                    "\"company_name\":\"{}\",\"security_name\":\"{}\",",
                    "\"venue\":\"{}\",\"sector\":\"{}\",\"industry\":\"{}\",",
                    "\"currency\":\"USD\",\"last_price\":{},",
                    "\"bid_price\":{},\"ask_price\":{},",
                    "\"change_percent\":{:.8},\"change_basis\":\"archive-window\",",
                    "\"exchange_time_utc\":{},\"received_at_utc\":\"{}\",",
                    "\"freshness_ms\":null,\"feed_name\":\"Spoofed full-day session\",",
                    "\"coverage_label\":\"Deterministic fictional venue; not exchange data\",",
                    "\"market_state\":\"{}\",\"session_state\":\"{}\",",
                    "\"semantic_state\":\"{}\",\"state_policy_fingerprint\":\"{}\",",
                    "\"sparkline\":[{}]}}"
                ),
                json_escape(&instrument.issuer_id),
                json_escape(&instrument.security_id),
                json_escape(&instrument.listing_id),
                json_escape(&instrument.symbol),
                json_escape(&instrument.company_name),
                json_escape(&instrument.security_name),
                json_escape(&instrument.venue),
                json_escape(&instrument.sector),
                json_escape(&instrument.industry),
                micros_as_decimal(latest.price_micros),
                optional_money_json(latest.bid_micros),
                optional_money_json(latest.ask_micros),
                change_percent,
                optional_timestamp_json(latest.price_event.occurred_at_utc.as_ref()),
                latest.price_event.received_at_utc,
                json_escape(&latest.market_status),
                json_escape(&latest.session_state),
                json_escape(&latest.semantic_state),
                policy.fingerprint,
                sparkline
            ));
        }
        if instruments_json.is_empty() {
            return HttpResponse::error(404, "no archive-backed market observations are available");
        }
        let generated_at = match Timestamp::now_utc() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let body = format!(
            concat!(
                "{{\"mode\":\"spoofed-live\",\"fictional\":true,",
                "\"generated_at_utc\":\"{}\",\"sequence\":{},",
                "\"state_policy_fingerprint\":\"{}\",\"instruments\":[{}]}}\n"
            ),
            generated_at,
            sequence,
            policy.fingerprint,
            instruments_json.join(",")
        );
        if let Ok(mut cache) = self.projection_cache.write() {
            cache.insert_market_dashboard(cache_key, body.clone());
        }
        HttpResponse::json(200, &body)
    }

    fn instrument_by_entity(&self, entity: &str) -> Option<&FictionalInstrument> {
        self.market_session
            .instruments
            .iter()
            .find(|instrument| instrument.issuer_id == entity)
    }

    fn simulation_inputs(&self) -> Result<SimulationInputs, DomainError> {
        let current_events = self.cdc.canonical_events_snapshot()?;
        let events = if current_events.is_empty() {
            match self.archive.read_latest_replay_pack()? {
                Some(pack) => pack.events,
                None => self.archive.read_intake_events()?,
            }
        } else {
            current_events
        };
        let listing_by_entity = self
            .market_session
            .instruments
            .iter()
            .map(|instrument| (instrument.issuer_id.clone(), instrument.listing_id.clone()))
            .collect::<BTreeMap<_, _>>();
        let fingerprints = fingerprints_with_market_tape(&self.fingerprints, &events);
        Ok(SimulationInputs {
            events,
            listing_by_entity,
            fingerprints,
        })
    }

    fn route_paper_lab(&self) -> HttpResponse {
        let (strategy, paper) = match self.runtime.read() {
            Ok(runtime) => (
                runtime.strategy_lab.clone(),
                runtime.paper_simulation.clone(),
            ),
            Err(_) => return HttpResponse::error(500, "runtime configuration lock is poisoned"),
        };
        let cache_key = format!(
            "generation={}|{}|{}",
            self.cdc.canonical_event_generation(),
            strategy.fingerprint,
            paper.config_fingerprint
        );
        let cached = self
            .projection_cache
            .read()
            .ok()
            .and_then(|cache| cache.paper_reports.get(&cache_key).cloned());
        if let Some(report) = cached {
            return HttpResponse::json(200, &paper_lab_json(&report));
        }
        let inputs = match self.simulation_inputs() {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        match run_strategy_lab_configured(
            &inputs.events,
            &inputs.listing_by_entity,
            strategy,
            paper,
            &inputs.fingerprints,
        ) {
            Ok(report) => {
                if let Ok(mut cache) = self.projection_cache.write() {
                    cache.insert_paper_report(cache_key, report.clone());
                }
                HttpResponse::json(200, &paper_lab_json(&report))
            }
            Err(error) if inputs.events.is_empty() => HttpResponse::error(404, &error.0),
            Err(error) => HttpResponse::error(500, &error.0),
        }
    }

    fn route_temporal(&self, path: &str, query: &str) -> HttpResponse {
        let parameters = match parse_query(query) {
            Ok(parameters) => parameters,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let Some(entity) = parameters.get("entity") else {
            return HttpResponse::error(400, "entity is required");
        };
        let Some(at) = parameters.get("at") else {
            return HttpResponse::error(400, "at knowledge time is required");
        };
        let at = match Timestamp::parse(at) {
            Ok(at) => at,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let runtime = match self.runtime.read() {
            Ok(runtime) => runtime.clone(),
            Err(_) => return HttpResponse::error(500, "runtime configuration lock is poisoned"),
        };
        if path == "/v1/fusion" {
            let projections = match fuse_parallel(
                &self.events,
                &runtime.fusion_policy,
                &at,
                runtime.max_workers,
            ) {
                Ok(value) => value,
                Err(error) => return HttpResponse::error(500, &error.0),
            };
            let selected = projections
                .into_iter()
                .filter(|projection| projection.subject_id == *entity)
                .collect::<Vec<_>>();
            return HttpResponse::json(
                200,
                &projection_array_json("derived-field-fusion", &selected),
            );
        }
        let replay = match replay_parallel(
            &self.events,
            &runtime.machine,
            &self.fingerprints,
            &at,
            runtime.max_workers,
        ) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        if path == "/v1/explanation" {
            return replay.explanation_json(entity, &self.events).map_or_else(
                || HttpResponse::error(404, "entity has no state at that knowledge time"),
                |body| HttpResponse::json(200, &body),
            );
        }
        replay.states.get(entity).map_or_else(
            || HttpResponse::error(404, "entity has no state at that knowledge time"),
            |state| {
                HttpResponse::json(
                    200,
                    &format!(
                        "{{\"subject_id\":\"{}\",\"knowledge_time_utc\":\"{}\",\"semantic_state\":\"{}\",\"fingerprint\":\"{}\"}}\n",
                        json_escape(entity),
                        at,
                        market_radar_domain::state_tokens(&state.atoms),
                        state.fingerprint
                    ),
                )
            },
        )
    }
}

fn projection_indices(total: usize, limit: usize) -> Vec<usize> {
    if total <= limit {
        return (0..total).collect();
    }
    if limit == 1 {
        return vec![total - 1];
    }
    (0..limit)
        .map(|position| position * (total - 1) / (limit - 1))
        .collect()
}

fn optional_timestamp_json(value: Option<&Timestamp>) -> String {
    value.map_or_else(|| "null".to_owned(), |value| format!("\"{value}\""))
}

fn micros_as_decimal(value: u64) -> String {
    format!("{}.{:06}", value / 1_000_000, value % 1_000_000)
}

fn optional_money_json(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), micros_as_decimal)
}

fn json_numeric_option(value: Option<&str>) -> String {
    value.map_or_else(
        || "null".to_owned(),
        |number| match number.parse::<f64>() {
            Ok(parsed) if parsed.is_finite() => number.to_owned(),
            _ => "null".to_owned(),
        },
    )
}

fn paper_lab_json(report: &PaperSimulationReport) -> String {
    let actions = report
        .actions
        .iter()
        .map(|action| {
            let decision = report
                .risk_decisions
                .iter()
                .find(|decision| decision.action_id == action.action_id);
            let fill = report
                .fills
                .iter()
                .find(|fill| fill.action_id == action.action_id);
            let (accepted, decision_reason) = decision
                .map_or((false, "decision missing"), |value| {
                    (value.accepted, value.reason.as_str())
                });
            let fill_json = fill.map_or_else(
                || "null".to_owned(),
                |value| {
                    format!(
                        concat!(
                            "{{\"fill_id\":\"{}\",\"price_micros\":{},",
                            "\"notional_micros\":{},\"transaction_cost_micros\":{}}}"
                        ),
                        value.fill_id,
                        value.price_micros,
                        value.notional_micros,
                        value.transaction_cost_micros
                    )
                },
            );
            format!(
                concat!(
                    "{{\"action_id\":\"{}\",\"known_at_utc\":\"{}\",",
                    "\"listing_id\":\"{}\",\"side\":\"{}\",\"quantity\":{},",
                    "\"strategy_id\":\"{}\",\"rationale\":\"{}\",",
                    "\"source_event_id\":\"{}\",\"accepted\":{},",
                    "\"decision_reason\":\"{}\",\"fill\":{}}}"
                ),
                action.action_id,
                action.known_at_utc,
                json_escape(&action.listing_id),
                action.side.token(),
                action.quantity,
                json_escape(&action.strategy_id),
                json_escape(&action.rationale),
                action.source_event_id,
                accepted,
                json_escape(decision_reason),
                fill_json
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let positions = report
        .ending_positions
        .iter()
        .map(|(listing, quantity)| format!("\"{}\":{}", json_escape(listing), quantity))
        .collect::<Vec<_>>()
        .join(",");
    let outcome = match report.net_profit_loss_micros.cmp(&0) {
        std::cmp::Ordering::Greater => "finished above its fictional starting balance",
        std::cmp::Ordering::Less => "finished below its fictional starting balance",
        std::cmp::Ordering::Equal => "finished flat after simulated costs",
    };
    format!(
        concat!(
            "{{\"mode\":\"simulation-only\",\"fictional\":true,",
            "\"broker_routing\":false,\"recommendation\":false,",
            "\"account_currency\":\"{}\",\"starting_cash_micros\":{},",
            "\"ending_cash_micros\":{},\"ending_net_liquidation_micros\":{},",
            "\"net_profit_loss_micros\":{},\"return_basis_points\":{},",
            "\"maximum_drawdown_basis_points\":{},\"accepted_actions\":{},",
            "\"rejected_actions\":{},\"fill_count\":{},",
            "\"algorithms\":[",
            "{{\"id\":\"momentum\",\"objective\":\"participate in a sustained move\",\"role\":\"proposal\"}},",
            "{{\"id\":\"mean-reversion\",\"objective\":\"inspect deviations from a rolling mean\",\"role\":\"proposal\"}},",
            "{{\"id\":\"volatility-avoidance\",\"objective\":\"veto entries above its configured movement cap\",\"role\":\"guardrail\"}},",
            "{{\"id\":\"do-nothing\",\"objective\":\"zero-action comparison\",\"role\":\"baseline\"}}],",
            "\"actions\":[{}],\"ending_positions\":{{{}}},",
            "\"end_of_day\":{{\"summary\":\"The coordinated teaching strategy {}. Every accepted proposal was liquidated at the end of the replay.\",",
            "\"limitations\":[\"Fictional deterministic prices are not evidence of market performance.\",",
            "\"This result is neither a recommendation nor a forecast.\",",
            "\"No broker, credentials, margin, shorting, options, or external order route exists in this path.\"]}},",
            "\"lineage\":{{\"strategy_fingerprint\":\"{}\",",
            "\"policy_fingerprint\":\"{}\",\"report_fingerprint\":\"{}\",",
            "\"event_tape_fingerprint\":\"{}\",\"code_fingerprint\":\"{}\",",
            "\"configuration_fingerprint\":\"{}\"}}}}\n"
        ),
        report.account_currency,
        report.starting_cash_micros,
        report.ending_cash_micros,
        report.ending_net_liquidation_micros,
        report.net_profit_loss_micros,
        report.return_basis_points,
        report.maximum_drawdown_basis_points,
        report.accepted_action_count(),
        report.rejected_action_count(),
        report.fills.len(),
        actions,
        positions,
        outcome,
        report.strategy_fingerprint,
        report.policy_fingerprint,
        report.report_fingerprint,
        report
            .input_fingerprints
            .get("event_tape")
            .unwrap_or("missing"),
        report.input_fingerprints.get("code").unwrap_or("missing"),
        report
            .input_fingerprints
            .get("configuration")
            .unwrap_or("missing")
    )
}

fn required_safe_identifier<'a>(
    parameters: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str, DomainError> {
    let value = parameters
        .get(key)
        .ok_or_else(|| DomainError(format!("{key} is required")))?;
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(DomainError(format!(
            "{key} must use 1-64 letters, numbers, hyphens, or underscores"
        )));
    }
    Ok(value)
}

fn count_files_with_extension(
    archive_root: &Path,
    relative_root: &str,
    extension: &str,
) -> Result<usize, DomainError> {
    fn visit(path: &Path, extension: &str, count: &mut usize) -> Result<(), DomainError> {
        if !path.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                visit(&entry.path(), extension, count)?;
            } else if entry.path().extension().and_then(|value| value.to_str()) == Some(extension) {
                *count += 1;
            }
        }
        Ok(())
    }

    let mut count = 0;
    visit(&archive_root.join(relative_root), extension, &mut count)?;
    Ok(count)
}

fn load_intake_events(archive_root: &Path) -> Result<Vec<CanonicalEvent>, DomainError> {
    fn visit(path: &Path, events: &mut Vec<CanonicalEvent>) -> Result<(), DomainError> {
        if !path.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                visit(&entry.path(), events)?;
            } else if entry.path().extension().and_then(|value| value.to_str()) == Some("mrevent") {
                events.push(CanonicalEvent::from_record(&fs::read(entry.path())?)?);
            }
        }
        Ok(())
    }

    let mut events = Vec::new();
    visit(&archive_root.join("intake-inbox"), &mut events)?;
    Ok(events)
}

fn load_ml_lab_report(repo_root: &Path) -> Result<String, DomainError> {
    let path = repo_root.join("ml/baselines/fictional-intraday-v1/report.json");
    let metadata = fs::metadata(&path)?;
    if metadata.len() > MAX_ML_LAB_REPORT_BYTES {
        return Err(DomainError(
            "the committed ML lab report exceeds its reviewed size limit".to_owned(),
        ));
    }
    let report = fs::read_to_string(path)?;
    for required in [
        "\"schema_version\": \"ml-lab-report-v1\"",
        "\"fictional\": true",
        "\"orders_permitted\": false",
        "\"recommendation\": false",
    ] {
        if !report.contains(required) {
            return Err(DomainError(format!(
                "the committed ML lab report is missing required invariant {required}"
            )));
        }
    }
    Ok(report)
}

fn config_value(text: &str, key: &str) -> Result<String, DomainError> {
    let values = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .filter(|(candidate, _)| *candidate == key)
        .map(|(_, value)| value.to_owned())
        .collect::<Vec<_>>();
    match values.as_slice() {
        [value] if !value.is_empty() => Ok(value.clone()),
        [] => Err(DomainError(format!("missing configuration value: {key}"))),
        _ => Err(DomainError(format!("duplicate configuration value: {key}"))),
    }
}

fn parse_runtime_workers(text: &str) -> Result<usize, DomainError> {
    let mut values = BTreeMap::new();
    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(|| {
            DomainError(format!(
                "runtime configuration line {} lacks '='",
                index + 1
            ))
        })?;
        if !matches!(key, "runtime_version" | "max_workers") {
            return Err(DomainError(format!(
                "unknown runtime configuration key: {key}"
            )));
        }
        if values.insert(key, value).is_some() {
            return Err(DomainError(format!(
                "duplicate runtime configuration key: {key}"
            )));
        }
    }
    if values.get("runtime_version") != Some(&"1.0.0") {
        return Err(DomainError(
            "runtime_version must be exactly 1.0.0".to_owned(),
        ));
    }
    let workers = values
        .get("max_workers")
        .ok_or_else(|| DomainError("max_workers is required".to_owned()))?
        .parse::<usize>()
        .map_err(|error| DomainError(format!("invalid max_workers value: {error}")))?;
    if !(1..=32).contains(&workers) {
        return Err(DomainError(
            "max_workers must stay between 1 and 32".to_owned(),
        ));
    }
    Ok(workers)
}

fn invalid_validation_json(kind: ConfigKind, text: &str, message: &str) -> String {
    format!(
        concat!(
            "{{\"valid\":false,\"kind\":\"{}\",\"candidate_fingerprint\":\"sha256:{}\",",
            "\"affected_projection_count\":0,\"affected_state_count\":0,",
            "\"messages\":[\"{}\"]}}\n"
        ),
        kind.token(),
        sha256_hex(text.as_bytes()),
        json_escape(message)
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub etag: Option<String>,
    content_type: &'static str,
    cache_control: &'static str,
}

impl HttpResponse {
    fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            body: body.to_owned(),
            etag: (status == 200).then(|| format!("\"sha256:{}\"", sha256_hex(body.as_bytes()))),
            content_type: "application/json; charset=utf-8",
            cache_control: "no-cache",
        }
    }

    fn static_asset(body: String, content_type: &'static str, immutable: bool) -> Self {
        Self {
            status: 200,
            etag: Some(format!("\"sha256:{}\"", sha256_hex(body.as_bytes()))),
            body,
            content_type,
            cache_control: if immutable {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            },
        }
    }

    fn not_modified(etag: String, content_type: &'static str, cache_control: &'static str) -> Self {
        Self {
            status: 304,
            body: String::new(),
            etag: Some(etag),
            content_type,
            cache_control,
        }
    }

    fn error(status: u16, message: &str) -> Self {
        Self::json(
            status,
            &format!("{{\"error\":\"{}\"}}\n", json_escape(message)),
        )
    }
}

pub fn serve(state: ApiState, bind: &str, max_connections: usize) -> Result<(), DomainError> {
    if max_connections == 0 || max_connections > 128 {
        return Err(DomainError(
            "HTTP worker count exceeds reviewed bounds".to_owned(),
        ));
    }
    if state.config_edits_enabled {
        let address = bind.parse::<SocketAddr>().map_err(|error| {
            DomainError(format!(
                "editable runtime requires a numeric loopback bind address: {error}"
            ))
        })?;
        if !address.ip().is_loopback() {
            return Err(DomainError(
                "editable runtime configuration may only bind to loopback".to_owned(),
            ));
        }
    }
    let listener = TcpListener::bind(bind)?;
    state.start_automated_ingestion()?;
    let state = Arc::new(state);
    let queue_capacity = max_connections.saturating_mul(4).min(512);
    let (sender, receiver) = sync_channel::<TcpStream>(queue_capacity);
    let receiver = Arc::new(Mutex::new(receiver));
    for worker in 0..max_connections {
        let state = Arc::clone(&state);
        let receiver = Arc::clone(&receiver);
        std::thread::Builder::new()
            .name(format!("market-radar-http-{worker}"))
            .spawn(move || {
                loop {
                    let next = receiver.lock().ok().and_then(|queue| queue.recv().ok());
                    let Some(mut stream) = next else {
                        break;
                    };
                    let _connection_result = handle_connection(&mut stream, &state);
                }
            })
            .map_err(|error| DomainError(format!("failed to start HTTP worker: {error}")))?;
    }
    for stream in listener.incoming() {
        match sender.try_send(stream?) {
            Ok(()) => {}
            Err(TrySendError::Full(mut stream)) => {
                write_http(
                    &mut stream,
                    &HttpResponse::error(503, "server request queue is full"),
                )?;
            }
            Err(TrySendError::Disconnected(_)) => {
                return Err(DomainError("HTTP worker queue disconnected".to_owned()));
            }
        }
    }
    Ok(())
}

fn handle_connection(stream: &mut TcpStream, state: &ApiState) -> Result<(), DomainError> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut request_bytes = Vec::new();
    let header_end = loop {
        let mut chunk = [0_u8; 4_096];
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            return write_http(stream, &HttpResponse::error(400, "incomplete HTTP request"));
        }
        request_bytes.extend_from_slice(&chunk[..count]);
        if let Some(index) = request_bytes
            .windows(4)
            .position(|value| value == b"\r\n\r\n")
        {
            break index + 4;
        }
        if request_bytes.len() > 8_192 {
            return write_http(
                stream,
                &HttpResponse::error(413, "HTTP headers are too large"),
            );
        }
    };
    let headers = std::str::from_utf8(&request_bytes[..header_end])
        .map_err(|error| DomainError(format!("HTTP headers are not UTF-8: {error}")))?;
    let mut lines = headers.split("\r\n");
    let first_line = lines
        .next()
        .ok_or_else(|| DomainError("HTTP request line is missing".to_owned()))?;
    let fields = first_line.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 3 || fields[2] != "HTTP/1.1" {
        return write_http(
            stream,
            &HttpResponse::error(400, "invalid HTTP request line"),
        );
    }
    let method = fields[0].to_owned();
    let target = fields[1].to_owned();
    let mut content_length = None;
    let mut content_type_is_text = false;
    let mut if_none_match = None;
    let mut host = None;
    let mut origin = None;
    for line in lines.filter(|line| !line.is_empty()) {
        let (name, value) = match line.split_once(':') {
            Some(parts) => parts,
            None => return write_http(stream, &HttpResponse::error(400, "invalid HTTP header")),
        };
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return write_http(
                stream,
                &HttpResponse::error(400, "transfer-encoded requests are unsupported"),
            );
        }
        if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return write_http(
                    stream,
                    &HttpResponse::error(400, "duplicate Content-Length header"),
                );
            }
            content_length =
                Some(value.trim().parse::<usize>().map_err(|error| {
                    DomainError(format!("invalid Content-Length header: {error}"))
                })?);
        }
        if name.eq_ignore_ascii_case("content-type") {
            content_type_is_text = value.trim().starts_with("text/plain");
        }
        if name.eq_ignore_ascii_case("if-none-match") {
            if_none_match = Some(value.trim().to_owned());
        }
        if name.eq_ignore_ascii_case("host") {
            if host.is_some() {
                return write_http(stream, &HttpResponse::error(400, "duplicate Host header"));
            }
            host = Some(value.trim().to_owned());
        }
        if name.eq_ignore_ascii_case("origin") {
            if origin.is_some() {
                return write_http(stream, &HttpResponse::error(400, "duplicate Origin header"));
            }
            origin = Some(value.trim().to_owned());
        }
    }
    if state.config_edits_enabled && !host.as_deref().is_some_and(is_loopback_authority) {
        return write_http(
            stream,
            &HttpResponse::error(403, "a loopback Host header is required"),
        );
    }
    if state.config_edits_enabled
        && method != "GET"
        && !origin.as_deref().is_some_and(is_loopback_origin)
    {
        return write_http(
            stream,
            &HttpResponse::error(403, "state changes require a loopback browser origin"),
        );
    }
    let content_length = content_length.unwrap_or(0);
    let body_limit = if target.starts_with("/v1/intake") {
        MAX_INTAKE_BYTES
    } else {
        MAX_CONFIG_BYTES
    };
    if content_length > body_limit {
        return write_http(
            stream,
            &HttpResponse::error(413, "request body exceeds the endpoint limit"),
        );
    }
    if content_length > 0 && !content_type_is_text {
        return write_http(
            stream,
            &HttpResponse::error(400, "request body must use text/plain"),
        );
    }
    let expected_length = header_end + content_length;
    while request_bytes.len() < expected_length {
        let mut chunk = [0_u8; 4_096];
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            return write_http(stream, &HttpResponse::error(400, "incomplete HTTP body"));
        }
        request_bytes.extend_from_slice(&chunk[..count]);
    }
    let body = std::str::from_utf8(&request_bytes[header_end..expected_length])
        .map_err(|error| DomainError(format!("HTTP body is not UTF-8: {error}")))?;
    let response = static_response(&state.repo_root, &method, &target)
        .unwrap_or_else(|| state.route_with_body(&method, &target, body));
    if method == "GET"
        && response.status == 200
        && response.etag.as_deref() == if_none_match.as_deref()
    {
        return write_http(
            stream,
            &HttpResponse::not_modified(
                response.etag.unwrap_or_default(),
                response.content_type,
                response.cache_control,
            ),
        );
    }
    write_http(stream, &response)
}

fn write_http(stream: &mut TcpStream, response: &HttpResponse) -> Result<(), DomainError> {
    let reason = match response.status {
        200 => "OK",
        201 => "Created",
        304 => "Not Modified",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        422 => "Unprocessable Content",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let etag = response
        .etag
        .as_ref()
        .map_or_else(String::new, |value| format!("ETag: {value}\r\n"));
    let headers = format!(
        concat!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\n",
            "Content-Length: {}\r\nCache-Control: {}\r\n{}",
            "Content-Security-Policy: default-src 'self'; connect-src 'self'; img-src 'self' data:; ",
            "style-src 'self' 'unsafe-inline'; script-src 'self'; object-src 'none'; base-uri 'none'; ",
            "frame-ancestors 'none'\r\n",
            "Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=()\r\n",
            "Referrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n",
            "X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n"
        ),
        response.status,
        reason,
        response.content_type,
        response.body.len(),
        response.cache_control,
        etag
    );
    stream.write_all(headers.as_bytes())?;
    stream.write_all(response.body.as_bytes())?;
    Ok(())
}

fn static_response(repo_root: &Path, method: &str, target: &str) -> Option<HttpResponse> {
    if method != "GET" {
        return None;
    }
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    let (relative, content_type, immutable) = match path {
        "/" | "/index.html" => ("index.html", "text/html; charset=utf-8", false),
        value if value.starts_with("/assets/") => {
            let relative = value.trim_start_matches('/');
            if !safe_static_path(relative) {
                return Some(HttpResponse::error(404, "static asset not found"));
            }
            let content_type = if relative.ends_with(".js") {
                "text/javascript; charset=utf-8"
            } else if relative.ends_with(".css") {
                "text/css; charset=utf-8"
            } else if relative.ends_with(".map") {
                "application/json; charset=utf-8"
            } else if relative.ends_with(".svg") {
                "image/svg+xml; charset=utf-8"
            } else {
                return Some(HttpResponse::error(404, "static asset type is not allowed"));
            };
            (relative, content_type, true)
        }
        _ => return None,
    };
    let path = repo_root.join("web/dist").join(relative);
    match fs::read_to_string(path) {
        Ok(body) => Some(HttpResponse::static_asset(body, content_type, immutable)),
        Err(error) if relative == "index.html" && error.kind() == std::io::ErrorKind::NotFound => {
            Some(HttpResponse::error(
                503,
                "the web UI has not been built; run the reviewed service installer",
            ))
        }
        Err(_) => Some(HttpResponse::error(404, "static asset not found")),
    }
}

fn safe_static_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains("..")
        && !path.contains('%')
        && !path.contains('\\')
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
        })
}

fn is_loopback_authority(value: &str) -> bool {
    if let Some(value) = value.strip_prefix('[') {
        let Some((host, suffix)) = value.split_once(']') else {
            return false;
        };
        let valid_suffix = suffix.is_empty()
            || suffix.strip_prefix(':').is_some_and(|port| {
                !port.is_empty() && port.chars().all(|value| value.is_ascii_digit())
            });
        return host == "::1" && valid_suffix;
    }
    let (host, valid_port) = value
        .rsplit_once(':')
        .map_or((value, true), |(host, port)| {
            (
                host,
                !port.is_empty() && port.chars().all(|value| value.is_ascii_digit()),
            )
        });
    valid_port && matches!(host, "127.0.0.1" | "localhost")
}

fn is_loopback_origin(value: &str) -> bool {
    let Some(authority) = value.strip_prefix("http://") else {
        return false;
    };
    !authority.contains('/') && is_loopback_authority(authority)
}

fn parse_query(query: &str) -> Result<BTreeMap<String, String>, DomainError> {
    let mut values = BTreeMap::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair
            .split_once('=')
            .ok_or_else(|| DomainError("query parameter lacks '='".to_owned()))?;
        let key = percent_decode(key)?;
        let value = percent_decode(value)?;
        if values.insert(key.clone(), value).is_some() {
            return Err(DomainError(format!("duplicate query parameter: {key}")));
        }
    }
    Ok(values)
}

fn percent_decode(value: &str) -> Result<String, DomainError> {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let text = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .map_err(|error| DomainError(format!("invalid percent encoding: {error}")))?;
                output.push(
                    u8::from_str_radix(text, 16).map_err(|error| {
                        DomainError(format!("invalid percent encoding: {error}"))
                    })?,
                );
                index += 3;
            }
            b'%' => return Err(DomainError("truncated percent encoding".to_owned())),
            b'+' => {
                output.push(b' ');
                index += 1;
            }
            byte => {
                output.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(output)
        .map_err(|error| DomainError(format!("decoded query is not UTF-8: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding_is_strict() {
        assert_eq!(percent_decode("issuer%3AASTER").unwrap(), "issuer:ASTER");
        assert!(percent_decode("bad%XX").is_err());
        assert!(percent_decode("bad%").is_err());
    }

    #[test]
    fn code_fingerprint_is_stable() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(
            fingerprint_code(&repo_root).unwrap(),
            fingerprint_code(&repo_root).unwrap()
        );
    }

    #[test]
    fn static_paths_are_narrow_and_do_not_traverse() {
        assert!(safe_static_path("assets/index-abc123.js"));
        assert!(safe_static_path("assets/index-abc123.css"));
        assert!(!safe_static_path("assets/../secret"));
        assert!(!safe_static_path("assets/%2e%2e/secret"));
        assert!(!safe_static_path("assets\\secret.js"));
        assert!(!safe_static_path("assets//secret.js"));
    }

    #[test]
    fn browser_boundary_accepts_only_loopback_http_origins() {
        assert!(is_loopback_authority("127.0.0.1:4173"));
        assert!(is_loopback_authority("localhost:4173"));
        assert!(is_loopback_authority("[::1]:4173"));
        assert!(!is_loopback_authority("[::1].attacker:4173"));
        assert!(!is_loopback_authority("market-radar.example"));
        assert!(is_loopback_origin("http://127.0.0.1:4173"));
        assert!(is_loopback_origin("http://localhost:4173"));
        assert!(!is_loopback_origin("https://127.0.0.1:4173"));
        assert!(!is_loopback_origin("http://attacker.example"));
    }
}
