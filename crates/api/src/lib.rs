//! End-to-end v2 vertical-slice orchestration and read-only HTTP routing.

mod intraday;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use market_radar_archive::{
    AuditBundle, DayManifest, LocalArchive, ReplayPack, copy_tree, verify_audit_bundle,
};
use market_radar_cdc::{
    CdcConfig, CdcSupervisor, CycleReport, FictionalInstrument, FictionalMarketSession,
};
use market_radar_domain::{
    CanonicalEvent, DomainError, Fingerprints, Timestamp, encode_fields, json_escape, sha256_hex,
};
use market_radar_fusion::{FusedFieldProjection, FusionPolicy, fuse_parallel};
use market_radar_intake::{
    CanonicalBatch, FixtureIntake, IngestionOutcome, IntakeLimits, IntakeRequest,
};
use market_radar_replay::{ReplayResult, StateMachine, replay_parallel};
use market_radar_secrets::ConnectorSecretConfig;
use market_radar_simulation::{
    PaperSimulationReport, SimulationResult, SimulationScenario, simulate_parallel,
};

use crate::intraday::{
    IntradayPoint, SemanticStatePolicy, fingerprints_with_market_tape, project_intraday_points,
    run_strategy_lab,
};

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
const MAX_CONFIG_AUDIT_ENTRIES: usize = 256;
const MAX_INTAKE_BYTES: usize = 1_048_576;
const MAX_RECENT_INTAKES: usize = 20;
const DEFAULT_REPLAY_POINTS: usize = 2_000;
const MAX_REPLAY_POINTS: usize = 10_000;
static INTAKE_REQUEST_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigKind {
    FusionPolicy,
    Runtime,
    StateMachine,
}

impl ConfigKind {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "fusion-policy" => Some(Self::FusionPolicy),
            "runtime" => Some(Self::Runtime),
            "state-machine" => Some(Self::StateMachine),
            _ => None,
        }
    }

    fn token(self) -> &'static str {
        match self {
            Self::FusionPolicy => "fusion-policy",
            Self::Runtime => "runtime",
            Self::StateMachine => "state-machine",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfigAuditEntry {
    revision: u64,
    kind: ConfigKind,
    prior_fingerprint: String,
    active_fingerprint: String,
    activated_at_utc: Timestamp,
}

impl ConfigAuditEntry {
    fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"revision\":{},\"kind\":\"{}\",",
                "\"prior_fingerprint\":\"{}\",\"active_fingerprint\":\"{}\",",
                "\"activated_at_utc\":\"{}\",\"actor\":\"local-admin-ui\"}}"
            ),
            self.revision,
            self.kind.token(),
            self.prior_fingerprint,
            self.active_fingerprint,
            self.activated_at_utc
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
    revision: u64,
    audit: Vec<ConfigAuditEntry>,
}

impl RuntimeConfiguration {
    fn runtime_fingerprint(&self) -> String {
        format!("runtime-workers:{}", self.max_workers)
    }

    fn to_json(&self, editable: bool) -> String {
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
                "\"audit\":[{}]}}\n"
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
            audit
        )
    }
}

#[derive(Debug)]
enum ValidatedConfig {
    FusionPolicy(FusionPolicy),
    Runtime(usize),
    StateMachine(StateMachine),
}

impl ValidatedConfig {
    fn fingerprint(&self, text: &str) -> String {
        match self {
            Self::FusionPolicy(policy) => policy.policy_id.clone(),
            Self::StateMachine(machine) => machine.fingerprint.clone(),
            Self::Runtime(_) => format!("sha256:{}", sha256_hex(text.as_bytes())),
        }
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
        format!(
            concat!(
                "{{\"valid\":true,\"kind\":\"{}\",\"candidate_fingerprint\":\"{}\",",
                "\"affected_projection_count\":{},\"affected_state_count\":{},",
                "\"messages\":[\"All semantic and safety checks passed.\"]}}\n"
            ),
            self.kind.token(),
            self.candidate.fingerprint(text),
            self.affected_projection_count,
            self.affected_state_count
        )
    }
}

#[derive(Debug, Clone)]
struct ArchivePriceSeries {
    points: Vec<IntradayPoint>,
    pack: Option<ReplayPack>,
}

#[derive(Debug, Clone)]
pub struct ApiState {
    events: Vec<CanonicalEvent>,
    fingerprints: Fingerprints,
    manifest_json: String,
    archive: LocalArchive,
    runtime: Arc<RwLock<RuntimeConfiguration>>,
    intake: FixtureIntake,
    intake_activity: Arc<RwLock<IntakeActivity>>,
    cdc: CdcSupervisor,
    repo_root: PathBuf,
    market_session: FictionalMarketSession,
    semantic_state_policy: SemanticStatePolicy,
    config_edits_enabled: bool,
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
        ConnectorSecretConfig::load(&repo_root.join("config/v2-connectors.conf"))
            .map_err(|error| DomainError(error.to_string()))?;
        let config = SliceConfig::load(repo_root)?;
        let archive = LocalArchive::new(archive_root)?;
        let events = archive.read_event_tape(&archive.find_unique("events.mrtape")?)?;
        let machine_text = fs::read_to_string(repo_root.join("config/v2-state-machine.conf"))?;
        let machine = StateMachine::parse(&machine_text)?;
        let fusion_policy_text =
            fs::read_to_string(repo_root.join("config/v2-fusion-policy.conf"))?;
        let fusion_policy = FusionPolicy::parse(&fusion_policy_text)?;
        let mut fingerprints = build_fingerprints(repo_root)?;
        fingerprints.insert_sha256(
            "state_machine",
            machine.fingerprint.trim_start_matches("sha256:"),
        );
        let machine_version = config_value(&machine_text, "state_machine_version")?;
        let intake = FixtureIntake::new(archive.clone(), config.limits, fingerprints.clone())?;
        let cdc_config = CdcConfig::load(repo_root)?;
        let market_session = cdc_config.market_session.clone().ok_or_else(|| {
            DomainError(
                "the configured source does not define a fictional market session".to_owned(),
            )
        })?;
        let semantic_state_policy = SemanticStatePolicy::load(repo_root)?;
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
        Ok(Self {
            events,
            fingerprints,
            manifest_json: fs::read_to_string(archive.find_unique("day-manifest.json")?)?,
            archive,
            runtime: Arc::new(RwLock::new(RuntimeConfiguration {
                machine,
                machine_text,
                machine_version,
                fusion_policy,
                fusion_policy_text,
                max_workers: config.limits.max_workers,
                revision: 0,
                audit: Vec::new(),
            })),
            intake,
            intake_activity: Arc::new(RwLock::new(intake_activity)),
            cdc,
            repo_root: repo_root.to_path_buf(),
            market_session,
            semantic_state_policy,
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
        }
        Ok(())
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
            "/v1/market-dashboard" => self.route_market_dashboard(),
            "/v1/market-replay" => self.route_market_replay(query),
            "/v1/paper-lab" => self.route_paper_lab(),
            "/v1/state" | "/v1/explanation" | "/v1/fusion" => self.route_temporal(path, query),
            _ => HttpResponse::json(404, "{\"error\":\"not found\"}\n"),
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
        let Some(activated_at) = parameters.get("at") else {
            return HttpResponse::error(400, "activation time is required");
        };
        let activated_at = match Timestamp::parse(activated_at) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(400, &error.0),
        };
        let validation = match self.validate_config(kind, body) {
            Ok(value) => value,
            Err(error) => return HttpResponse::error(422, &error.0),
        };
        self.activate_config(validation, body, base, activated_at)
    }

    fn config_response(&self) -> HttpResponse {
        match self.runtime.read() {
            Ok(runtime) => HttpResponse::json(200, &runtime.to_json(self.config_edits_enabled)),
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
        }
    }

    fn activate_config(
        &self,
        validation: ConfigValidation,
        text: &str,
        base: &str,
        activated_at_utc: Timestamp,
    ) -> HttpResponse {
        let mut runtime = match self.runtime.write() {
            Ok(value) => value,
            Err(_) => return HttpResponse::error(500, "runtime configuration lock is poisoned"),
        };
        let current = match validation.kind {
            ConfigKind::FusionPolicy => runtime.fusion_policy.policy_id.clone(),
            ConfigKind::Runtime => runtime.runtime_fingerprint(),
            ConfigKind::StateMachine => runtime.machine.fingerprint.clone(),
        };
        if current != base {
            return HttpResponse::error(
                409,
                "configuration changed after review; reload and review again",
            );
        }
        let active_fingerprint = validation.candidate.fingerprint(text);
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
        }
        runtime.revision += 1;
        let revision = runtime.revision;
        runtime.audit.push(ConfigAuditEntry {
            revision,
            kind: validation.kind,
            prior_fingerprint: current,
            active_fingerprint,
            activated_at_utc,
        });
        if runtime.audit.len() > MAX_CONFIG_AUDIT_ENTRIES {
            runtime.audit.remove(0);
        }
        HttpResponse::json(200, &runtime.to_json(self.config_edits_enabled))
    }

    fn latest_knowledge_time(&self) -> Result<Timestamp, DomainError> {
        self.events
            .iter()
            .map(|event| &event.first_seen_at_utc)
            .max()
            .cloned()
            .ok_or_else(|| DomainError("event tape is empty".to_owned()))
    }

    fn archive_price_events(&self, entity: &str) -> Result<ArchivePriceSeries, DomainError> {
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
        let points = project_intraday_points(&events, entity, &self.semantic_state_policy);
        Ok(ArchivePriceSeries { points, pack })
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
        let series = match self.archive_price_events(entity) {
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
                    self.semantic_state_policy.fingerprint,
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
        let mut instruments_json = Vec::new();
        let mut sequence = 0_u64;
        for instrument in &self.market_session.instruments {
            let points = match self.archive_price_events(&instrument.issuer_id) {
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
                self.semantic_state_policy.fingerprint,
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
        HttpResponse::json(
            200,
            &format!(
                concat!(
                    "{{\"mode\":\"spoofed-live\",\"fictional\":true,",
                    "\"generated_at_utc\":\"{}\",\"sequence\":{},",
                    "\"state_policy_fingerprint\":\"{}\",\"instruments\":[{}]}}\n"
                ),
                generated_at,
                sequence,
                self.semantic_state_policy.fingerprint,
                instruments_json.join(",")
            ),
        )
    }

    fn instrument_by_entity(&self, entity: &str) -> Option<&FictionalInstrument> {
        self.market_session
            .instruments
            .iter()
            .find(|instrument| instrument.issuer_id == entity)
    }

    fn route_paper_lab(&self) -> HttpResponse {
        let events = match self.archive.read_latest_replay_pack() {
            Ok(Some(pack)) => pack.events,
            Ok(None) => match self.archive.read_intake_events() {
                Ok(events) => events,
                Err(error) => return HttpResponse::error(500, &error.0),
            },
            Err(error) => return HttpResponse::error(500, &error.0),
        };
        let listing_by_entity = self
            .market_session
            .instruments
            .iter()
            .map(|instrument| (instrument.issuer_id.clone(), instrument.listing_id.clone()))
            .collect::<BTreeMap<_, _>>();
        let fingerprints = fingerprints_with_market_tape(&self.fingerprints, &events);
        match run_strategy_lab(&events, &listing_by_entity, &self.repo_root, &fingerprints) {
            Ok(report) => HttpResponse::json(200, &paper_lab_json(&report)),
            Err(error) if events.is_empty() => HttpResponse::error(404, &error.0),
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
}

impl HttpResponse {
    fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            body: body.to_owned(),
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
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let mut stream = stream?;
        if active.load(Ordering::Acquire) >= max_connections {
            write_http(
                &mut stream,
                &HttpResponse::error(503, "server is at its configured concurrency limit"),
            )?;
            continue;
        }
        active.fetch_add(1, Ordering::AcqRel);
        let state = Arc::clone(&state);
        let active = Arc::clone(&active);
        std::thread::spawn(move || {
            let _guard = ActiveGuard(active);
            let _ = handle_connection(&mut stream, &state);
        });
    }
    Ok(())
}

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn handle_connection(stream: &mut TcpStream, state: &ApiState) -> Result<(), DomainError> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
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
    write_http(stream, &state.route_with_body(&method, &target, body))
}

fn write_http(stream: &mut TcpStream, response: &HttpResponse) -> Result<(), DomainError> {
    let reason = match response.status {
        200 => "OK",
        201 => "Created",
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
    let headers = format!(
        concat!(
            "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\n",
            "Content-Length: {}\r\nCache-Control: no-store\r\n",
            "X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n"
        ),
        response.status,
        reason,
        response.body.len()
    );
    stream.write_all(headers.as_bytes())?;
    stream.write_all(response.body.as_bytes())?;
    Ok(())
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
}
