use std::path::PathBuf;

use market_radar_api::{ApiState, run_pipeline, serve, verify_restore};
use market_radar_domain::DomainError;

fn main() {
    if let Err(error) = run() {
        eprintln!("market-radar-v2: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), DomainError> {
    let mut arguments = std::env::args().skip(1);
    let command = arguments.next().unwrap_or_else(|| "help".to_owned());
    let options = parse_options(arguments.collect())?;
    let repo_root = options
        .get("repo-root")
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    let archive_root = options.get("archive-root").map_or_else(
        || repo_root.join("archives/generated/fictional-day"),
        PathBuf::from,
    );
    let audit_root = options.get("audit-root").map_or_else(
        || repo_root.join("audits/generated/fictional-day"),
        PathBuf::from,
    );
    match command.as_str() {
        "run" => {
            let result = run_pipeline(&repo_root, &archive_root, &audit_root)?;
            println!(
                "manifest={} events={} receipts={} duplicate_receipts={} quarantined={} state={} audit_files={}",
                result.manifest_id,
                result.event_count,
                result.receipt_count,
                result.duplicate_receipts,
                result.quarantined_receipts,
                result.closing_state_fingerprint,
                result.audit_file_count
            );
            Ok(())
        }
        "verify" => {
            let result = verify_restore(&repo_root, &archive_root, &audit_root)?;
            println!(
                "verified events={} state={} audit_files={}",
                result.event_count, result.closing_state_fingerprint, result.audit_file_count
            );
            Ok(())
        }
        "serve" => {
            let bind = options.get("bind").map_or("127.0.0.1:8787", String::as_str);
            let allow_config_edits =
                options
                    .get("allow-config-edits")
                    .map_or(Ok(false), |value| match value.as_str() {
                        "true" => Ok(true),
                        "false" => Ok(false),
                        _ => Err(DomainError(
                            "allow-config-edits must be true or false".to_owned(),
                        )),
                    })?;
            let max_connections = options
                .get("max-connections")
                .map_or(Ok(16_usize), |value| {
                    value.parse::<usize>().map_err(|error| {
                        DomainError(format!("invalid max-connections value: {error}"))
                    })
                })?;
            let state =
                ApiState::load_with_config_edits(&repo_root, &archive_root, allow_config_edits)?;
            let mode = if allow_config_edits {
                "local editable-session"
            } else {
                "read-only"
            };
            println!("{mode} fictional API listening on http://{bind}");
            serve(state, bind, max_connections)
        }
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        _ => Err(DomainError(format!("unknown command: {command}"))),
    }
}

fn parse_options(
    arguments: Vec<String>,
) -> Result<std::collections::BTreeMap<String, String>, DomainError> {
    let mut options = std::collections::BTreeMap::new();
    let mut index = 0;
    while index < arguments.len() {
        let key = arguments[index]
            .strip_prefix("--")
            .ok_or_else(|| DomainError(format!("expected --option, found {}", arguments[index])))?;
        let value = arguments
            .get(index + 1)
            .ok_or_else(|| DomainError(format!("option --{key} requires a value")))?;
        if options.insert(key.to_owned(), value.clone()).is_some() {
            return Err(DomainError(format!("duplicate option: --{key}")));
        }
        index += 2;
    }
    Ok(options)
}

fn print_help() {
    println!(concat!(
        "Market Radar v2 fictional vertical slice\n\n",
        "Commands:\n",
        "  market-radar-v2 run [--repo-root PATH] [--archive-root PATH] [--audit-root PATH]\n",
        "  market-radar-v2 verify [same path options]\n",
        "  market-radar-v2 serve [--repo-root PATH] [--archive-root PATH] ",
        "[--bind 127.0.0.1:8787] [--max-connections 16] ",
        "[--allow-config-edits false]\n\n",
        "The server serves only the committed fictional dataset. Runtime config edits are ",
        "off by default and loopback-only when enabled. Validated snapshots and their audit ",
        "history are durable; ingestion/storage changes wait for a controlled restart.\n"
    ));
}
