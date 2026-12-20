use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use market_radar_api::{ApiState, restore_and_verify, run_pipeline, serve};
use market_radar_config::fingerprint as config_fingerprint;
use market_radar_connectors::{
    AlpacaAssetAdapter, SecCompanyTickerExchangeAdapter, SecurityMasterIngestion,
};
use market_radar_domain::{CanonicalEvent, EventDraft, Fingerprints, ObservationKind, Timestamp};
use market_radar_fusion::FusionPolicy;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temporary_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "market-radar-vertical-slice-{label}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn complete_slice_is_deterministic_restorable_and_read_only() {
    let root = temporary_root("integration");
    let first_archive = root.join("first/archive");
    let first_audit = root.join("first/audit");
    let second_archive = root.join("second/archive");
    let second_audit = root.join("second/audit");
    let restored_archive = root.join("restored/archive");
    let repo = repo_root();

    let first = run_pipeline(&repo, &first_archive, &first_audit).unwrap();
    let second = run_pipeline(&repo, &second_archive, &second_audit).unwrap();
    assert_eq!(first.manifest_id, second.manifest_id);
    assert_eq!(
        first.closing_state_fingerprint,
        second.closing_state_fingerprint
    );
    assert_eq!(first.simulation_results, second.simulation_results);
    assert_eq!(first.event_count, 5);
    assert_eq!(first.receipt_count, 4);
    assert_eq!(first.duplicate_receipts, 1);
    assert_eq!(first.quarantined_receipts, 0);
    assert!(first.audit_file_count >= 10);

    let conflict = first
        .fusion_projections
        .iter()
        .find(|projection| {
            projection.subject_id == "issuer:ASTER" && projection.field == "issuer_status"
        })
        .unwrap();
    assert_eq!(conflict.selected_value.as_deref(), Some("operating"));
    assert!(conflict.conflicting_values);
    assert_eq!(conflict.candidates.len(), 2);

    assert_tree_files_equal(&first_archive, &second_archive);
    assert_tree_files_equal(&first_audit, &second_audit);

    let restored =
        restore_and_verify(&repo, &first_archive, &restored_archive, &first_audit).unwrap();
    assert_eq!(
        restored.closing_state_fingerprint,
        first.closing_state_fingerprint
    );
    assert_eq!(restored.event_count, first.event_count);

    let api = Arc::new(ApiState::load(&repo, &first_archive).unwrap());
    assert_eq!(api.route("POST", "/v1/state").status, 405);
    let explanation = api.route(
        "GET",
        "/v1/explanation?entity=issuer%3AASTER&at=2026-12-16T16%3A00%3A00Z",
    );
    assert_eq!(explanation.status, 200);
    assert!(explanation.body.contains("why-semantic-state"));
    assert!(explanation.body.contains("receipt_ids"));
    let fusion = api.route(
        "GET",
        "/v1/fusion?entity=issuer%3AASTER&at=2026-12-16T16%3A00%3A00Z",
    );
    assert_eq!(fusion.status, 200);
    assert!(fusion.body.contains("\"selected_value\":\"operating\""));
    assert!(fusion.body.contains("\"conflicting_values\":true"));

    std::thread::scope(|scope| {
        for _ in 0..24 {
            let api = Arc::clone(&api);
            scope.spawn(move || {
                let state = api.route(
                    "GET",
                    "/v1/state?entity=issuer%3AASTER&at=2026-12-16T16%3A00%3A00Z",
                );
                let explanation = api.route(
                    "GET",
                    "/v1/explanation?entity=issuer%3AASTER&at=2026-12-16T16%3A00%3A00Z",
                );
                let fusion = api.route(
                    "GET",
                    "/v1/fusion?entity=issuer%3AASTER&at=2026-12-16T16%3A00%3A00Z",
                );
                assert_eq!(
                    (state.status, explanation.status, fusion.status),
                    (200, 200, 200)
                );
            });
        }
    });
    assert!(serve((*api).clone(), "127.0.0.1:0", 0).is_err());
    assert!(serve((*api).clone(), "127.0.0.1:0", 129).is_err());

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn runtime_config_is_guarded_validated_atomic_and_audited() {
    let root = temporary_root("runtime-config");
    let archive = root.join("archive");
    let audit = root.join("audit");
    let repo = repo_root();
    run_pipeline(&repo, &archive, &audit).unwrap();

    let read_only = ApiState::load(&repo, &archive).unwrap();
    let public_config = read_only.route("GET", "/v1/config");
    assert_eq!(public_config.status, 200);
    assert!(public_config.body.contains("\"editable\":false"));
    assert_eq!(
        read_only
            .route_with_body(
                "PUT",
                "/v1/config/runtime?base=runtime-workers%3A4&at=2026-12-16T17%3A00%3A00Z",
                "runtime_version=1.0.0\nmax_workers=8\n",
            )
            .status,
        403
    );

    let editable = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    let default_policy_text =
        fs::read_to_string(repo.join("config/v2-fusion-policy.conf")).unwrap();
    let default_policy = FusionPolicy::parse(&default_policy_text).unwrap();
    let reversed_policy = concat!(
        "policy_version=1.0.1\n",
        "field.last_price_usd=TradeObservation\n",
        "field.issuer_status=BroadcastObservation>FilingObservation\n",
        "field.filing_accession=FilingObservation\n"
    );
    let validation =
        editable.route_with_body("POST", "/v1/config/fusion-policy/validate", reversed_policy);
    assert_eq!(validation.status, 200);
    assert!(validation.body.contains("\"valid\":true"));
    assert!(
        validation.body.contains("\"affected_projection_count\":4"),
        "{}",
        validation.body
    );

    let activation = editable.route_with_body(
        "PUT",
        &format!(
            "/v1/config/fusion-policy?base={}&at=2026-12-16T17%3A00%3A00Z",
            default_policy.policy_id
        ),
        reversed_policy,
    );
    assert_eq!(activation.status, 200);
    assert!(activation.body.contains("\"revision\":1"));
    assert!(activation.body.contains("\"kind\":\"fusion-policy\""));
    assert!(activation.body.contains("\"actor\":\"local-admin-ui\""));

    let fusion = editable.route(
        "GET",
        "/v1/fusion?entity=issuer%3AASTER&at=2026-12-16T16%3A00%3A00Z",
    );
    assert_eq!(fusion.status, 200);
    assert!(fusion.body.contains("\"selected_value\":\"rumored-pause\""));
    assert!(fusion.body.contains("\"conflicting_values\":true"));
    assert_eq!(fusion.body.matches("\"event_id\"").count(), 4);

    let stale = editable.route_with_body(
        "PUT",
        &format!(
            "/v1/config/fusion-policy?base={}&at=2026-12-16T17%3A00%3A01Z",
            default_policy.policy_id
        ),
        &default_policy_text,
    );
    assert_eq!(stale.status, 409);

    let invalid_machine = concat!(
        "state_machine_version=1.0.1\n",
        "TradeObservation=attention-observed\n",
        "FilingObservation=filing-evidence-available\n",
        "BroadcastObservation=attention-observed\n"
    );
    let invalid =
        editable.route_with_body("POST", "/v1/config/state-machine/validate", invalid_machine);
    assert_eq!(invalid.status, 200);
    assert!(invalid.body.contains("\"valid\":false"));
    let current_machine = market_radar_replay::StateMachine::parse(
        &fs::read_to_string(repo.join("config/v2-state-machine.conf")).unwrap(),
    )
    .unwrap();
    let rejected = editable.route_with_body(
        "PUT",
        &format!(
            "/v1/config/state-machine?base={}&at=2026-12-16T17%3A00%3A02Z",
            current_machine.fingerprint
        ),
        invalid_machine,
    );
    assert_eq!(rejected.status, 422);

    let runtime = editable.route_with_body(
        "PUT",
        "/v1/config/runtime?base=runtime-workers%3A4&at=2026-12-16T17%3A00%3A03Z",
        "runtime_version=1.0.0\nmax_workers=8\n",
    );
    assert_eq!(runtime.status, 200);
    assert!(runtime.body.contains("\"max_workers\":8"));
    assert!(runtime.body.contains("\"revision\":2"));
    assert_eq!(
        editable
            .route_with_body(
                "POST",
                "/v1/config/runtime/validate",
                "runtime_version=1.0.0\nmax_workers=33\n",
            )
            .status,
        200
    );
    assert!(
        editable
            .route_with_body(
                "POST",
                "/v1/config/runtime/validate",
                "runtime_version=1.0.0\nmax_workers=33\n",
            )
            .body
            .contains("\"valid\":false")
    );

    assert!(serve(editable, "0.0.0.0:0", 16).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn every_configuration_family_is_versioned_and_restart_impact_is_explicit() {
    let root = temporary_root("configuration-registry");
    let archive = root.join("archive");
    let audit = root.join("audit");
    let repo = repo_root();
    run_pipeline(&repo, &archive, &audit).unwrap();

    let editable = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    let initial = editable.route("GET", "/v1/config");
    assert_eq!(initial.status, 200);
    for kind in [
        "fusion-policy",
        "runtime",
        "state-machine",
        "market-states",
        "strategy-lab",
        "paper-simulation",
        "ingestion",
    ] {
        assert!(initial.body.contains(&format!("\"kind\":\"{kind}\"")));
    }
    assert!(initial.body.contains("\"pending_restart\":false"));

    let market_states = fs::read_to_string(repo.join("config/v2-market-states.conf")).unwrap();
    let adjusted_states =
        market_states.replace("bull_return_basis_points=35", "bull_return_basis_points=36");
    let review = editable.route_with_body(
        "POST",
        "/v1/config/market-states/validate",
        &adjusted_states,
    );
    assert_eq!(review.status, 200);
    assert!(review.body.contains("\"valid\":true"));
    let activated = editable.route_with_body(
        "PUT",
        &format!(
            "/v1/config/market-states?base={}&at=2000-01-01T00%3A00%3A00Z",
            config_fingerprint(&market_states)
        ),
        &adjusted_states,
    );
    assert_eq!(activated.status, 200);
    assert!(!activated.body.contains("\"activated_at_utc\":\"2000-01-01"));

    let ingestion = fs::read_to_string(repo.join("config/v2-ingestion.conf")).unwrap();
    let adjusted_ingestion = ingestion.replace("poll_interval_ms=250", "poll_interval_ms=500");
    let review =
        editable.route_with_body("POST", "/v1/config/ingestion/validate", &adjusted_ingestion);
    assert_eq!(review.status, 200);
    assert!(review.body.contains("\"valid\":true"));
    let activated = editable.route_with_body(
        "PUT",
        &format!(
            "/v1/config/ingestion?base={}",
            config_fingerprint(&ingestion)
        ),
        &adjusted_ingestion,
    );
    assert_eq!(activated.status, 200);
    assert!(activated.body.contains("\"pending_restart\":true"));
    drop(editable);

    let restarted = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    let active = restarted.route("GET", "/v1/config");
    assert!(active.body.contains("poll_interval_ms=500"));
    assert!(active.body.contains("\"pending_restart\":false"));
    assert!(active.body.contains("\"revision\":2"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_intake_is_receipt_first_deduplicated_and_publicly_disabled() {
    let root = temporary_root("ui-intake");
    let archive = root.join("archive");
    let audit = root.join("audit");
    let repo = repo_root();
    run_pipeline(&repo, &archive, &audit).unwrap();

    let read_only = ApiState::load(&repo, &archive).unwrap();
    assert_eq!(
        read_only
            .route_with_body(
                "POST",
                "/v1/intake?connector_id=guided-ui&source_id=guided-market&source_url=https%3A%2F%2Fmarket.example.invalid%2Fintake%2Ftest",
                "not stored",
            )
            .status,
        403
    );

    let editable = Arc::new(ApiState::load_with_config_edits(&repo, &archive, true).unwrap());
    let payload = concat!(
        "MARKET-RADAR-FICTIONAL/1\n",
        "source_url=https://market.example.invalid/intake/test\n",
        "fictional=true\n---\n",
        "TradeObservation|issuer:GUIDED|||1|last_price_usd|12.34|observation\n"
    );
    let target = "/v1/intake?connector_id=guided-ui&source_id=guided-market&source_url=https%3A%2F%2Fmarket.example.invalid%2Fintake%2Ftest";
    let first = editable.route_with_body("POST", target, payload);
    assert_eq!(first.status, 201, "{}", first.body);
    assert!(first.body.contains("\"status\":\"accepted\""));
    assert!(first.body.contains("\"new_semantic_event_count\":1"));
    assert!(first.body.contains("\"sealed_replay_updated\":false"));

    let duplicate = editable.route_with_body("POST", target, payload);
    assert_eq!(duplicate.status, 201, "{}", duplicate.body);
    assert!(duplicate.body.contains("\"semantic_duplicate_count\":1"));
    let status = editable.route("GET", "/v1/intake");
    assert_eq!(status.status, 200);
    assert!(status.body.contains("\"enabled\":true"));
    assert!(status.body.contains("\"stored_receipts\":6"));
    assert!(archive.join("intake-inbox").exists());
    assert!(archive.join("quality").exists());
    assert!(archive.join("semantic-validation").exists());

    let reloaded = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    let after_restart = reloaded.route_with_body("POST", target, payload);
    assert_eq!(after_restart.status, 201, "{}", after_restart.body);
    assert!(
        after_restart
            .body
            .contains("\"semantic_duplicate_count\":1")
    );

    let parallel_payload = concat!(
        "MARKET-RADAR-FICTIONAL/1\n",
        "source_url=https://market.example.invalid/intake/test\n",
        "fictional=true\n---\n",
        "TradeObservation|issuer:GUIDED|||2|last_price_usd|12.35|observation\n"
    );
    let duplicate_responses = Arc::new(AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..12 {
            let editable = Arc::clone(&editable);
            let duplicate_responses = Arc::clone(&duplicate_responses);
            scope.spawn(move || {
                let response = editable.route_with_body("POST", target, parallel_payload);
                assert_eq!(response.status, 201, "{}", response.body);
                if response.body.contains("\"semantic_duplicate_count\":1") {
                    duplicate_responses.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    assert_eq!(duplicate_responses.load(Ordering::Relaxed), 11);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn automated_cdc_advances_durable_cursor_and_reports_storage_health() {
    let root = temporary_root("automated-cdc");
    let archive = root.join("archive");
    let audit = root.join("audit");
    let repo = repo_root();
    run_pipeline(&repo, &archive, &audit).unwrap();

    let read_only = ApiState::load(&repo, &archive).unwrap();
    let paused = read_only.route("GET", "/v1/ingestion");
    assert_eq!(paused.status, 200);
    assert!(paused.body.contains("\"effective_enabled\":false"));
    assert!(read_only.run_automated_ingestion_cycle().is_err());

    let editable = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    let first = editable.run_automated_ingestion_cycle().unwrap();
    assert_eq!(first.committed_cursor, 100);
    let available = first.available_records;
    let mut committed = first.committed_cursor;
    while committed < available as u64 {
        committed = editable
            .run_automated_ingestion_cycle()
            .unwrap()
            .committed_cursor;
    }
    assert_eq!(committed, 540);
    let health = editable.route("GET", "/v1/ingestion");
    assert_eq!(health.status, 200);
    assert!(health.body.contains("\"state\":\"caught-up\""));
    assert!(health.body.contains("\"committed\":540"));
    assert!(health.body.contains("\"lag\":0"));
    assert!(health.body.contains("\"accepted_changes\":540"));
    assert!(health.body.contains("\"warm\""));
    assert!(health.body.contains("\"objects\":540"));
    assert!(health.body.contains("\"compression\":\"mrlzss-v1\""));
    assert!(health.body.contains("\"replay_packs\":"), "{}", health.body);

    let replay = editable.route("GET", "/v1/market-replay?entity=issuer%3AASTER&limit=100");
    assert_eq!(replay.status, 200, "{}", replay.body);
    assert!(replay.body.contains("\"mode\":\"archive-replay\""));
    assert!(replay.body.contains("\"compression\":\"mrlzss-v1\""));
    assert!(replay.body.contains("\"total_points\":27"));
    assert_eq!(replay.body.matches("\"event_id\"").count(), 27);
    assert!(replay.body.contains("\"semantic_state\""));
    assert!(replay.body.contains("\"policy_fingerprint\""));
    assert!(
        replay
            .body
            .contains("\"transition\":{\"status\":\"initial\"")
    );
    assert!(replay.body.contains("\"status\":\"valid\""));
    assert!(replay.body.contains("\"status\":\"rejected\""));
    assert!(replay.body.contains("\"transition-rejected\""));
    assert!(replay.body.contains("Retained "));
    let halted = editable.route("GET", "/v1/market-replay?entity=issuer%3AQUANTA&limit=100");
    assert_eq!(halted.status, 200, "{}", halted.body);
    assert!(halted.body.contains("\"market_status\":\"halted\""));
    assert!(
        halted
            .body
            .contains("\"semantic_state\":\"Trading halted\"")
    );
    assert!(
        halted
            .body
            .contains("\"candidate_state\":\"Trading halted\"")
    );
    assert!(halted.body.contains("\"thin-liquidity\""));
    assert_eq!(
        editable
            .route("GET", "/v1/market-replay?entity=issuer%3AUNKNOWN")
            .status,
        404
    );

    let dashboard = editable.route("GET", "/v1/market-dashboard");
    assert_eq!(dashboard.status, 200, "{}", dashboard.body);
    assert!(dashboard.body.contains("\"mode\":\"spoofed-live\""));
    assert!(dashboard.body.contains("\"symbol\":\"XYZF\""));
    assert!(dashboard.body.contains("\"symbol\":\"NMBF\""));
    assert!(dashboard.body.contains("\"symbol\":\"HBRF\""));
    assert!(dashboard.body.contains("\"symbol\":\"QNTF\""));
    assert!(!dashboard.body.contains("\"bid_price\":null"));

    let paper = editable.route("GET", "/v1/paper-lab");
    assert_eq!(paper.status, 200, "{}", paper.body);
    assert!(paper.body.contains("\"mode\":\"simulation-only\""));
    assert!(paper.body.contains("\"broker_routing\":false"));
    assert!(paper.body.contains("\"id\":\"do-nothing\""));
    assert!(paper.body.contains("\"end_of_day\""));

    let ml_lab = editable.route("GET", "/v1/ml-lab");
    assert_eq!(ml_lab.status, 200, "{}", ml_lab.body);
    assert!(
        ml_lab
            .body
            .contains("\"schema_version\": \"ml-lab-report-v1\"")
    );
    assert!(ml_lab.body.contains("\"model_scope\": \"pooled\""));
    assert!(ml_lab.body.contains("\"security_count\": 4"));
    assert!(
        ml_lab
            .body
            .contains("\"status\": \"experimental-challenger\"")
    );
    assert!(
        ml_lab
            .body
            .contains("\"prediction_to_action_permitted\": false")
    );
    assert!(ml_lab.body.contains("\"orders_permitted\": false"));
    assert!(
        archive
            .join("runtime/checkpoints/fictional-market-stream.mrcheckpoint")
            .is_file()
    );

    let restarted = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    assert_eq!(
        restarted
            .run_automated_ingestion_cycle()
            .unwrap()
            .accepted_changes,
        0
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn security_master_starts_fictional_then_loads_durable_provider_claims() {
    let root = temporary_root("security-master-api");
    let archive = root.join("archive");
    let audit = root.join("audit");
    let repo = repo_root();
    run_pipeline(&repo, &archive, &audit).unwrap();

    let initial = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    let universe = initial.route("GET", "/v1/security-master?limit=10");
    assert_eq!(universe.status, 200, "{}", universe.body);
    assert!(universe.body.contains("\"mode\":\"fictional-seed\""));
    assert!(universe.body.contains("\"entries\":4"));
    assert!(universe.body.contains("\"symbol\":\"XYZF\""));
    let fictional_identity = initial.route("GET", "/v1/security-master/resolve?symbol=XYZF");
    assert_eq!(
        fictional_identity.status, 200,
        "{}",
        fictional_identity.body
    );
    assert!(
        fictional_identity
            .body
            .contains("\"status\":\"resolved-provisional\"")
    );
    assert!(
        fictional_identity
            .body
            .contains("\"company_id\":\"issuer:ASTER\"")
    );
    assert!(
        fictional_identity
            .body
            .contains("\"observation_subject_rewritten\":false")
    );
    assert!(
        fictional_identity
            .body
            .contains("\"orders_permitted\":false")
    );
    let unknown_identity = initial.route("GET", "/v1/security-master/resolve?symbol=AAPL");
    assert_eq!(unknown_identity.status, 200, "{}", unknown_identity.body);
    assert!(unknown_identity.body.contains("\"status\":\"unresolved\""));
    assert_eq!(
        initial
            .route("GET", "/v1/security-master/resolve?symbol=lower")
            .status,
        400
    );
    let connectors = initial.route("GET", "/v1/connectors");
    assert_eq!(connectors.status, 200);
    assert!(
        connectors
            .body
            .contains("\"provider_id\":\"alpaca-market-data\"")
    );
    assert!(connectors.body.contains("\"orders_permitted\":false"));
    let public = ApiState::load(&repo, &archive).unwrap();
    assert_eq!(
        public
            .route("GET", "/v1/security-master/resolve?symbol=XYZF")
            .status,
        200
    );
    assert_eq!(
        public
            .route_with_body("POST", "/v1/security-master/refresh", "owner@example.com")
            .status,
        403
    );
    assert_eq!(
        public
            .route_with_body("POST", "/v1/security-master/refresh/alpaca", "")
            .status,
        403
    );
    let live_health = public.route("GET", "/v1/live-market");
    assert_eq!(live_health.status, 200, "{}", live_health.body);
    assert!(live_health.body.contains("\"orders_permitted\":false"));
    assert!(
        live_health
            .body
            .contains("\"credentials_configured\":false")
    );
    assert!(live_health.body.contains("\"gap_backfill_attempts\":0"));
    assert!(live_health.body.contains("\"sealed_replay_events\":0"));
    let recorder = public.route("GET", "/v1/live-market/recorder");
    assert_eq!(recorder.status, 200, "{}", recorder.body);
    assert!(recorder.body.contains("\"enabled\":true"));
    assert!(
        recorder
            .body
            .contains("\"timestamp_resolution\":\"microsecond\"")
    );
    assert!(recorder.body.contains("\"orders_permitted\":false"));
    assert_eq!(
        public
            .route_with_body("PUT", "/v1/live-market/recorder", "enabled=false")
            .status,
        403
    );
    assert_eq!(
        public
            .route_with_body("POST", "/v1/live-market/replay/publish", "")
            .status,
        403
    );
    assert_eq!(
        public
            .route("GET", "/v1/live-market/replay?symbol=AAPL")
            .status,
        403
    );
    assert_eq!(public.route("GET", "/v1/ml-data-factory").status, 403);
    assert_eq!(public.route("GET", "/v1/daily-ingestion").status, 403);
    assert_eq!(public.route("GET", "/v1/session-operations").status, 403);
    assert_eq!(
        public
            .route_with_body("POST", "/v1/session-operations", "")
            .status,
        403
    );
    assert_eq!(
        public
            .route_with_body("POST", "/v1/ml-data-factory/materialize", "")
            .status,
        403
    );
    assert_eq!(
        public
            .route_with_body(
                "POST",
                "/v1/live-market/start",
                concat!(
                    "live_market_version=1.0.0\n",
                    "feed=test\n",
                    "symbols=FAKEPACA\n",
                    "timeout_seconds=15\n",
                    "max_reconnect_attempts=5\n"
                ),
            )
            .status,
        403
    );
    assert_eq!(
        public
            .route_with_body(
                "POST",
                "/v1/live-market/credentials",
                concat!(
                    "MARKET-RADAR-ALPACA-CREDENTIALS/1\n",
                    "key_id=PKTESTKEY12345678\n",
                    "secret_key=TESTSECRET1234567890\n"
                ),
            )
            .status,
        403
    );

    let local_archive = market_radar_archive::LocalArchive::new(&archive).unwrap();
    SecurityMasterIngestion::new(local_archive.clone())
        .ingest(
            &SecCompanyTickerExchangeAdapter,
            br#"{"data":[[320193,"Apple Inc.","AAPL","Nasdaq"],[789019,"MICROSOFT CORP","MSFT","Nasdaq"]]}"#,
            Timestamp::parse("2026-12-18T16:00:00Z").unwrap(),
        )
        .unwrap();
    SecurityMasterIngestion::new(local_archive.clone())
        .ingest(
            &AlpacaAssetAdapter,
            br#"[{"id":"b0b6dd9d-8b9b-48a9-ba46-b9d54906e415","class":"us_equity","exchange":"NASDAQ","symbol":"AAPL","name":"Apple Inc. Common Stock","status":"active","tradable":true,"marginable":true,"shortable":true,"easy_to_borrow":true,"fractionable":true,"attributes":[]}]"#,
            Timestamp::parse("2026-12-18T16:00:00.000001Z").unwrap(),
        )
        .unwrap();
    let external_events = [
        ("last_price_usd", "126.550000", 8_u64),
        ("trade_size_shares", "2", 9_u64),
    ]
    .into_iter()
    .map(|(measure, value, source_sequence)| {
        CanonicalEvent::from_draft(
            EventDraft {
                kind: ObservationKind::Trade,
                subject_id: "listing:provider-projection:alpaca:AAPL".to_owned(),
                occurred_at_utc: Some(Timestamp::parse("2026-12-18T15:51:44.208Z").unwrap()),
                published_at_utc: None,
                source_sequence,
                source_url: "https://data.alpaca.markets/v2/stocks/AAPL/trades".to_owned(),
                measure: measure.to_owned(),
                value: value.to_owned(),
            },
            format!("sha256:{}", "a".repeat(64)),
            format!("sha256:{}", "b".repeat(64)),
            Timestamp::parse("2026-12-18T15:51:46Z").unwrap(),
            Fingerprints::default(),
        )
    })
    .collect::<Vec<_>>();
    local_archive
        .write_external_entity_replay_pack(
            "alpaca-market-data",
            "listing:provider-projection:alpaca:AAPL",
            "market-observation",
            "2026-12-18",
            &external_events,
        )
        .unwrap();
    local_archive
        .write_external_replay_pack("alpaca-market-data", "2026-12-18", &external_events)
        .unwrap();
    let reloaded = ApiState::load_with_config_edits(&repo, &archive, true).unwrap();
    let external_replay = reloaded.route("GET", "/v1/live-market/replay?symbol=AAPL&limit=100");
    assert_eq!(external_replay.status, 200, "{}", external_replay.body);
    assert!(
        external_replay
            .body
            .contains("\"mode\":\"sealed-external-replay\"")
    );
    assert!(external_replay.body.contains("\"last_price\":126.550000"));
    assert!(external_replay.body.contains("\"orders_permitted\":false"));
    let factory_status = reloaded.route("GET", "/v1/ml-data-factory");
    assert_eq!(factory_status.status, 200, "{}", factory_status.body);
    assert!(
        factory_status
            .body
            .contains("\"schema_version\":\"ml-data-factory-status-v1\"")
    );
    assert!(factory_status.body.contains("\"replay_packs\":1"));
    assert!(factory_status.body.contains("\"incomplete_points\":1"));
    assert!(factory_status.body.contains("\"orders_permitted\":false"));
    let daily_ingestion = reloaded.route("GET", "/v1/daily-ingestion");
    assert_eq!(daily_ingestion.status, 200, "{}", daily_ingestion.body);
    assert!(
        daily_ingestion
            .body
            .contains("\"schema_version\":\"daily-ingestion-coordinator-v1\"")
    );
    assert!(
        daily_ingestion
            .body
            .contains("\"identity_before_observation\":true")
    );
    assert!(
        daily_ingestion
            .body
            .contains("\"automatic_model_training_permitted\":false")
    );
    assert!(daily_ingestion.body.contains("\"orders_permitted\":false"));
    let operations = reloaded.route("GET", "/v1/session-operations");
    assert_eq!(operations.status, 200, "{}", operations.body);
    assert!(
        operations
            .body
            .contains("\"schema_version\":\"session-operations-v1\"")
    );
    assert!(operations.body.contains("\"symbol\":\"FAKEPACA\""));
    assert!(
        operations
            .body
            .contains("\"does_not_prove\":\"IEX entitlement or market-data quality\"")
    );
    assert!(operations.body.contains("\"orders_permitted\":false"));
    let preflight = reloaded.route_with_body("POST", "/v1/session-operations", "");
    assert_eq!(preflight.status, 201, "{}", preflight.body);
    assert!(preflight.body.contains("\"preflight_persisted\":true"));
    assert!(
        preflight
            .body
            .contains("\"schema_version\":\"session-preflight-audit-v1\"")
    );
    assert!(
        archive
            .join("audits/session-preflight/latest.mrindex")
            .is_file()
    );
    let materialization = reloaded.route_with_body("POST", "/v1/ml-data-factory/materialize", "");
    assert_eq!(materialization.status, 201, "{}", materialization.body);
    assert!(
        materialization
            .body
            .contains("\"schema_version\":\"ml-data-materialization-v1\"")
    );
    assert!(materialization.body.contains("\"feature_rows\":0"));
    assert!(
        materialization
            .body
            .contains("\"future_labels_physically_separate\":true")
    );
    let provider = reloaded.route("GET", "/v1/security-master?q=AAPL&limit=10");
    assert_eq!(provider.status, 200, "{}", provider.body);
    assert!(
        provider
            .body
            .contains("\"mode\":\"multi-source-projection\"")
    );
    assert!(provider.body.contains("\"company_name\":\"Apple Inc.\""));
    assert!(
        provider
            .body
            .contains("\"truth_status\":\"policy-projected-provider-claims\"")
    );
    assert!(provider.body.contains("\"source_claim_count\":2"));
    assert!(provider.body.contains("\"providers\":2"));
    assert!(!provider.body.contains("MICROSOFT"));
    let resolved = reloaded.route(
        "GET",
        "/v1/security-master/resolve?symbol=AAPL&at=2026-12-18T16:00:00.000002Z",
    );
    assert_eq!(resolved.status, 200, "{}", resolved.body);
    assert!(
        resolved
            .body
            .contains("\"status\":\"resolved-provisional\"")
    );
    assert!(
        resolved
            .body
            .contains("\"company_id\":\"issuer:sec-cik:0000320193\"")
    );
    assert!(resolved.body.contains("\"fingerprint\":\"sha256:"));
    assert!(
        resolved
            .body
            .contains("\"schema_version\":\"identity-resolution-v2\"")
    );
    assert!(resolved.body.contains("\"candidate_count\":2"));
    assert!(resolved.body.contains("\"identity_cluster_count\":1"));
    assert!(resolved.body.contains("\"field\":\"company_name\""));
    assert!(resolved.body.contains("\"agreement\":\"conflict\""));
    assert!(
        resolved
            .body
            .contains("\"provider_subject_id\":\"listing:provider-projection:alpaca:AAPL\"")
    );
    let before_snapshot = reloaded.route(
        "GET",
        "/v1/security-master/resolve?symbol=AAPL&at=2026-12-18T15:59:59.999999Z",
    );
    assert_eq!(before_snapshot.status, 200, "{}", before_snapshot.body);
    assert!(
        before_snapshot
            .body
            .contains("\"status\":\"not-known-at-cutoff\"")
    );
    assert!(before_snapshot.body.contains("\"selected\":null"));
    fs::remove_dir_all(root).unwrap();
}

fn assert_tree_files_equal(left: &Path, right: &Path) {
    let left_files = collect_files(left);
    let right_files = collect_files(right);
    assert_eq!(
        left_files.keys().collect::<Vec<_>>(),
        right_files.keys().collect::<Vec<_>>()
    );
    for (relative, left_bytes) in left_files {
        assert_eq!(left_bytes, right_files[&relative], "{}", relative.display());
    }
}

fn collect_files(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn visit(
        root: &Path,
        current: &Path,
        output: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>,
    ) {
        let mut entries = fs::read_dir(current)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            if entry.file_type().unwrap().is_dir() {
                visit(root, &entry.path(), output);
            } else {
                output.insert(
                    entry.path().strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(entry.path()).unwrap(),
                );
            }
        }
    }
    let mut output = std::collections::BTreeMap::new();
    visit(root, root, &mut output);
    output
}
