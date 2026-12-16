use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use market_radar_api::{ApiState, restore_and_verify, run_pipeline, serve};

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
