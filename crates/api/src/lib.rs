//! End-to-end v2 vertical-slice orchestration and read-only HTTP routing.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use market_radar_archive::{
    AuditBundle, DayManifest, LocalArchive, copy_tree, verify_audit_bundle,
};
use market_radar_domain::{
    CanonicalEvent, DomainError, Fingerprints, Timestamp, encode_fields, json_escape, sha256_hex,
};
use market_radar_fusion::{FusedFieldProjection, FusionPolicy, fuse_parallel};
use market_radar_intake::{
    CanonicalBatch, FixtureIntake, IngestionOutcome, IntakeLimits, IntakeRequest,
};
use market_radar_replay::{ReplayResult, StateMachine, replay_parallel};
use market_radar_simulation::{SimulationResult, SimulationScenario, simulate_parallel};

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
    fingerprints.insert_sha256(
        "ontology",
        sha256_hex(&fs::read(repo_root.join("ontology/market-radar-core.ttl"))?),
    );
    fingerprints.insert_sha256(
        "shapes",
        sha256_hex(&fs::read(
            repo_root.join("ontology/market-radar-shapes.ttl"),
        )?),
    );
    let config_paths = [
        "config/v2-fictional-slice.conf",
        "config/v2-state-machine.conf",
        "config/v2-fusion-policy.conf",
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

#[derive(Debug, Clone)]
pub struct ApiState {
    events: Vec<CanonicalEvent>,
    machine: StateMachine,
    fingerprints: Fingerprints,
    fusion_policy: FusionPolicy,
    max_workers: usize,
    manifest_json: String,
}

impl ApiState {
    pub fn load(repo_root: &Path, archive_root: &Path) -> Result<Self, DomainError> {
        let config = SliceConfig::load(repo_root)?;
        let archive = LocalArchive::new(archive_root)?;
        let events = archive.read_event_tape(&archive.find_unique("events.mrtape")?)?;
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
        Ok(Self {
            events,
            machine,
            fingerprints,
            fusion_policy,
            max_workers: config.limits.max_workers,
            manifest_json: fs::read_to_string(archive.find_unique("day-manifest.json")?)?,
        })
    }

    #[must_use]
    pub fn route(&self, method: &str, target: &str) -> HttpResponse {
        if method != "GET" {
            return HttpResponse::json(405, "{\"error\":\"read-only API; GET required\"}\n");
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        match path {
            "/health" => HttpResponse::json(
                200,
                "{\"status\":\"ok\",\"mode\":\"read-only-fictional-demo\"}\n",
            ),
            "/v1/manifest" => HttpResponse::json(200, &self.manifest_json),
            "/v1/state" | "/v1/explanation" | "/v1/fusion" => self.route_temporal(path, query),
            _ => HttpResponse::json(404, "{\"error\":\"not found\"}\n"),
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
        if path == "/v1/fusion" {
            let projections =
                match fuse_parallel(&self.events, &self.fusion_policy, &at, self.max_workers) {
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
            &self.machine,
            &self.fingerprints,
            &at,
            self.max_workers,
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
    let listener = TcpListener::bind(bind)?;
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
    let mut bytes = [0_u8; 8_192];
    let count = stream.read(&mut bytes)?;
    let request = std::str::from_utf8(&bytes[..count])
        .map_err(|error| DomainError(format!("HTTP request is not UTF-8: {error}")))?;
    let first_line = request
        .lines()
        .next()
        .ok_or_else(|| DomainError("HTTP request line is missing".to_owned()))?;
    let fields = first_line.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 3 || fields[2] != "HTTP/1.1" {
        return write_http(
            stream,
            &HttpResponse::error(400, "invalid HTTP request line"),
        );
    }
    write_http(stream, &state.route(fields[0], fields[1]))
}

fn write_http(stream: &mut TcpStream, response: &HttpResponse) -> Result<(), DomainError> {
    let reason = match response.status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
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
