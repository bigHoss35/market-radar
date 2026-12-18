//! Fail-closed secret references for connectors and always-on deployments.
//!
//! Secret values never belong in repository configuration. Production uses
//! projected files under a restricted root; environment lookup is an explicit
//! local-development exception.

use std::collections::BTreeMap;
use std::fmt::{Debug, Formatter};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_SECRET_BYTES: u64 = 8_192;
const ALPACA_KEYCHAIN_SERVICE: &str = "com.market-radar.alpaca-market-data";
const ALPACA_KEYCHAIN_ACCOUNT: &str = "alpaca-market-data";
const KEYCHAIN_WRITE_TIMEOUT: Duration = Duration::from_secs(12);
const KEYCHAIN_EXPECT_SCRIPT: &str = r#"
log_user 0
set timeout 10
if {[gets stdin credential] < 0} { exit 64 }
spawn /usr/bin/security add-generic-password -a alpaca-market-data -s com.market-radar.alpaca-market-data -l {Market Radar Alpaca market data} -U -w
expect -exact {password data for new item: }
send -- "$credential\r"
expect -exact {retype password for new item: }
send -- "$credential\r"
expect eof
set result [wait]
exit [lindex $result 3]
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectorSecretConfig {
    pub version: String,
    pub alpaca_enabled: bool,
    pub alpaca_feed: String,
    pub alpaca_key_id: SecretReference,
    pub alpaca_secret_key: SecretReference,
    pub projected_root: PathBuf,
    pub allow_environment_secrets: bool,
}

impl ConnectorSecretConfig {
    pub fn load(path: &Path) -> Result<Self, SecretError> {
        let text = fs::read_to_string(path)
            .map_err(|_| SecretError("connector configuration is unavailable".to_owned()))?;
        let mut values = BTreeMap::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                SecretError(format!(
                    "connector configuration line {} lacks '='",
                    index + 1
                ))
            })?;
            if !matches!(
                key,
                "connector_config_version"
                    | "alpaca.enabled"
                    | "alpaca.feed"
                    | "alpaca.key_id_secret"
                    | "alpaca.secret_key_secret"
                    | "alpaca.secret_root"
                    | "alpaca.allow_environment_secrets"
            ) {
                return Err(SecretError(format!(
                    "unknown connector configuration key: {key}"
                )));
            }
            if values.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(SecretError(format!(
                    "duplicate connector configuration key: {key}"
                )));
            }
        }
        let version = required(&values, "connector_config_version")?.to_owned();
        if version != "1.0.0" {
            return Err(SecretError(
                "connector_config_version must be exactly 1.0.0".to_owned(),
            ));
        }
        let alpaca_enabled = parse_bool(required(&values, "alpaca.enabled")?)?;
        let alpaca_feed = required(&values, "alpaca.feed")?.to_owned();
        if alpaca_feed != "sip" {
            return Err(SecretError(
                "the reviewed v2 market feed must be sip".to_owned(),
            ));
        }
        let alpaca_key_id = SecretReference::parse(required(&values, "alpaca.key_id_secret")?)?;
        let alpaca_secret_key =
            SecretReference::parse(required(&values, "alpaca.secret_key_secret")?)?;
        let projected_root = PathBuf::from(required(&values, "alpaca.secret_root")?);
        if !projected_root.is_absolute() {
            return Err(SecretError(
                "alpaca.secret_root must be an absolute path".to_owned(),
            ));
        }
        let allow_environment_secrets =
            parse_bool(required(&values, "alpaca.allow_environment_secrets")?)?;
        for reference in [&alpaca_key_id, &alpaca_secret_key] {
            match reference {
                SecretReference::ProjectedFile(path) if !path.starts_with(&projected_root) => {
                    return Err(SecretError(
                        "connector secret reference is outside alpaca.secret_root".to_owned(),
                    ));
                }
                SecretReference::LocalEnvironment(_) if !allow_environment_secrets => {
                    return Err(SecretError(
                        "environment secret reference requires an explicit local override"
                            .to_owned(),
                    ));
                }
                _ => {}
            }
        }
        Ok(Self {
            version,
            alpaca_enabled,
            alpaca_feed,
            alpaca_key_id,
            alpaca_secret_key,
            projected_root,
            allow_environment_secrets,
        })
    }
}

fn required<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, SecretError> {
    values
        .get(key)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| SecretError(format!("missing connector configuration value: {key}")))
}

fn parse_bool(value: &str) -> Result<bool, SecretError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(SecretError(
            "connector boolean must be true or false".to_owned(),
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretReference {
    ProjectedFile(PathBuf),
    LocalEnvironment(String),
}

impl SecretReference {
    pub fn parse(value: &str) -> Result<Self, SecretError> {
        if let Some(path) = value.strip_prefix("file:") {
            let path = PathBuf::from(path);
            if !path.is_absolute()
                || path.components().any(|component| {
                    matches!(
                        component,
                        std::path::Component::CurDir | std::path::Component::ParentDir
                    )
                })
            {
                return Err(SecretError(
                    "projected secret reference must use a normalized absolute path".to_owned(),
                ));
            }
            return Ok(Self::ProjectedFile(path));
        }
        if let Some(name) = value.strip_prefix("env:") {
            if name.is_empty()
                || name.len() > 128
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
            {
                return Err(SecretError(
                    "environment secret reference has an invalid name".to_owned(),
                ));
            }
            return Ok(Self::LocalEnvironment(name.to_owned()));
        }
        Err(SecretError(
            "secret reference must start with file: or env:".to_owned(),
        ))
    }
}

pub struct SecretValue {
    bytes: Vec<u8>,
}

impl SecretValue {
    pub fn expose_utf8(&self) -> Result<&str, SecretError> {
        std::str::from_utf8(&self.bytes)
            .map_err(|_| SecretError("secret value is not valid UTF-8".to_owned()))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

impl Debug for SecretValue {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretValue([REDACTED])")
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretError(pub String);

impl std::fmt::Display for SecretError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SecretError {}

/// A short-lived Alpaca market-data credential pair. It is intentionally not
/// cloneable, serializable, displayable, or debuggable. Both buffers are
/// cleared when the value leaves scope.
pub struct AlpacaCredentialPair {
    key_id: Vec<u8>,
    secret_key: Vec<u8>,
}

impl AlpacaCredentialPair {
    pub fn parse_request(body: &str) -> Result<Self, SecretError> {
        if body.len() > 1_024 {
            return Err(SecretError(
                "credential request exceeds the reviewed byte limit".to_owned(),
            ));
        }
        let mut lines = body.lines();
        if lines.next() != Some("MARKET-RADAR-ALPACA-CREDENTIALS/1") {
            return Err(SecretError(
                "credential request has an invalid format".to_owned(),
            ));
        }
        let key_id = lines
            .next()
            .and_then(|line| line.strip_prefix("key_id="))
            .ok_or_else(|| SecretError("credential request lacks key_id".to_owned()))?;
        let secret_key = lines
            .next()
            .and_then(|line| line.strip_prefix("secret_key="))
            .ok_or_else(|| SecretError("credential request lacks secret_key".to_owned()))?;
        if lines.any(|line| !line.is_empty()) {
            return Err(SecretError(
                "credential request contains unexpected fields".to_owned(),
            ));
        }
        Self::new(key_id.as_bytes().to_vec(), secret_key.as_bytes().to_vec())
    }

    fn new(mut key_id: Vec<u8>, mut secret_key: Vec<u8>) -> Result<Self, SecretError> {
        if !valid_alpaca_token(&key_id) || !valid_alpaca_token(&secret_key) {
            key_id.fill(0);
            secret_key.fill(0);
            return Err(SecretError(
                "Alpaca market-data credentials must be 8-256 ASCII letters, digits, '-' or '_'"
                    .to_owned(),
            ));
        }
        Ok(Self { key_id, secret_key })
    }

    pub fn key_id_utf8(&self) -> Result<&str, SecretError> {
        std::str::from_utf8(&self.key_id)
            .map_err(|_| SecretError("Alpaca key ID is not UTF-8".to_owned()))
    }

    pub fn secret_key_utf8(&self) -> Result<&str, SecretError> {
        std::str::from_utf8(&self.secret_key)
            .map_err(|_| SecretError("Alpaca secret key is not UTF-8".to_owned()))
    }

    fn encoded_for_keychain(&self) -> Vec<u8> {
        let mut encoded = Vec::with_capacity(self.key_id.len() + self.secret_key.len() + 1);
        encoded.extend_from_slice(&self.key_id);
        encoded.push(b':');
        encoded.extend_from_slice(&self.secret_key);
        encoded
    }
}

impl Drop for AlpacaCredentialPair {
    fn drop(&mut self) {
        self.key_id.fill(0);
        self.secret_key.fill(0);
    }
}

fn valid_alpaca_token(value: &[u8]) -> bool {
    (8..=256).contains(&value.len())
        && value
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn write_keychain_password_input<W: Write>(input: &mut W, encoded: &[u8]) -> std::io::Result<()> {
    input.write_all(encoded)?;
    input.write_all(b"\n")
}

/// Local development vault backed by one atomic macOS Keychain generic
/// password item. The pair is stored together to avoid half-updated keys.
/// Production deployments continue to use projected-file references.
#[derive(Debug, Clone, Default)]
pub struct MacOsKeychainVault;

impl MacOsKeychainVault {
    #[must_use]
    pub const fn supported() -> bool {
        cfg!(target_os = "macos")
    }

    pub fn is_configured(&self) -> Result<bool, SecretError> {
        if !Self::supported() {
            return Ok(false);
        }
        let status = Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                ALPACA_KEYCHAIN_SERVICE,
                "-a",
                ALPACA_KEYCHAIN_ACCOUNT,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|_| SecretError("macOS Keychain status is unavailable".to_owned()))?;
        Ok(status.success())
    }

    pub fn store(&self, pair: &AlpacaCredentialPair) -> Result<(), SecretError> {
        if !Self::supported() {
            return Err(SecretError(
                "the local credential vault requires macOS Keychain".to_owned(),
            ));
        }
        let mut encoded = pair.encoded_for_keychain();
        let result = (|| {
            // `security -w` deliberately reads from a terminal instead of an
            // ordinary pipe. macOS-bundled `expect` waits for each prompt and
            // supplies the value through a private pseudo-terminal. The value
            // remains absent from process arguments, files, logs, and archives.
            let mut child = Command::new("/usr/bin/expect")
                .args(["-c", KEYCHAIN_EXPECT_SCRIPT])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| SecretError("macOS Keychain write could not start".to_owned()))?;
            let mut input = child
                .stdin
                .take()
                .ok_or_else(|| SecretError("macOS Keychain input is unavailable".to_owned()))?;
            write_keychain_password_input(&mut input, &encoded)
                .map_err(|_| SecretError("macOS Keychain write failed".to_owned()))?;
            drop(input);
            let started = Instant::now();
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status,
                    Ok(None) if started.elapsed() < KEYCHAIN_WRITE_TIMEOUT => {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    Ok(None) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(SecretError(
                            "macOS Keychain write timed out without storing credentials".to_owned(),
                        ));
                    }
                    Err(_) => {
                        return Err(SecretError(
                            "macOS Keychain write did not finish".to_owned(),
                        ));
                    }
                }
            };
            if !status.success() {
                return Err(SecretError(
                    "macOS Keychain rejected the credential update".to_owned(),
                ));
            }
            Ok(())
        })();
        encoded.fill(0);
        result
    }

    pub fn load(&self) -> Result<AlpacaCredentialPair, SecretError> {
        if !Self::supported() {
            return Err(SecretError(
                "the local credential vault requires macOS Keychain".to_owned(),
            ));
        }
        let output = Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                ALPACA_KEYCHAIN_SERVICE,
                "-a",
                ALPACA_KEYCHAIN_ACCOUNT,
                "-w",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map_err(|_| SecretError("macOS Keychain read could not start".to_owned()))?;
        if !output.status.success() {
            return Err(SecretError(
                "Alpaca market-data credentials are not configured".to_owned(),
            ));
        }
        let mut encoded = output.stdout;
        while encoded
            .last()
            .is_some_and(|byte| matches!(byte, b'\n' | b'\r'))
        {
            encoded.pop();
        }
        let result = encoded
            .iter()
            .position(|byte| *byte == b':')
            .ok_or_else(|| SecretError("stored credential pair is invalid".to_owned()))
            .and_then(|split| {
                AlpacaCredentialPair::new(encoded[..split].to_vec(), encoded[split + 1..].to_vec())
            });
        encoded.fill(0);
        result
    }

    pub fn delete(&self) -> Result<(), SecretError> {
        if !Self::supported() {
            return Ok(());
        }
        let status = Command::new("/usr/bin/security")
            .args([
                "delete-generic-password",
                "-s",
                ALPACA_KEYCHAIN_SERVICE,
                "-a",
                ALPACA_KEYCHAIN_ACCOUNT,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|_| SecretError("macOS Keychain delete is unavailable".to_owned()))?;
        if status.success() || !self.is_configured()? {
            Ok(())
        } else {
            Err(SecretError(
                "macOS Keychain could not remove the credential pair".to_owned(),
            ))
        }
    }
}

#[derive(Debug, Clone)]
pub struct SecretResolver {
    projected_root: PathBuf,
    allow_local_environment: bool,
}

impl SecretResolver {
    #[must_use]
    pub fn production(projected_root: impl Into<PathBuf>) -> Self {
        Self {
            projected_root: projected_root.into(),
            allow_local_environment: false,
        }
    }

    #[must_use]
    pub fn local_development(projected_root: impl Into<PathBuf>) -> Self {
        Self {
            projected_root: projected_root.into(),
            allow_local_environment: true,
        }
    }

    pub fn resolve(&self, reference: &SecretReference) -> Result<SecretValue, SecretError> {
        match reference {
            SecretReference::ProjectedFile(path) => self.resolve_projected_file(path),
            SecretReference::LocalEnvironment(name) => {
                if !self.allow_local_environment {
                    return Err(SecretError(
                        "environment secrets are disabled in production mode".to_owned(),
                    ));
                }
                let value = std::env::var_os(name).ok_or_else(|| {
                    SecretError("referenced local environment secret is unavailable".to_owned())
                })?;
                let bytes = value
                    .into_string()
                    .map_err(|_| SecretError("local environment secret is not UTF-8".to_owned()))?
                    .into_bytes();
                validate_secret_bytes(bytes)
            }
        }
    }

    fn resolve_projected_file(&self, path: &Path) -> Result<SecretValue, SecretError> {
        let root = self
            .projected_root
            .canonicalize()
            .map_err(|_| SecretError("projected secret root is unavailable".to_owned()))?;
        let resolved = path
            .canonicalize()
            .map_err(|_| SecretError("projected secret file is unavailable".to_owned()))?;
        if !resolved.starts_with(&root) {
            return Err(SecretError(
                "projected secret resolves outside the allowed root".to_owned(),
            ));
        }
        let metadata = fs::metadata(&resolved)
            .map_err(|_| SecretError("projected secret metadata is unavailable".to_owned()))?;
        if !metadata.is_file() || metadata.len() > MAX_SECRET_BYTES {
            return Err(SecretError(
                "projected secret must be a regular file no larger than 8 KiB".to_owned(),
            ));
        }
        validate_file_permissions(&metadata)?;
        let bytes = fs::read(&resolved)
            .map_err(|_| SecretError("projected secret could not be read".to_owned()))?;
        validate_secret_bytes(bytes)
    }
}

fn validate_secret_bytes(mut bytes: Vec<u8>) -> Result<SecretValue, SecretError> {
    while bytes
        .last()
        .is_some_and(|byte| matches!(byte, b'\n' | b'\r'))
    {
        bytes.pop();
    }
    if bytes.is_empty() || bytes.len() as u64 > MAX_SECRET_BYTES || bytes.contains(&0) {
        bytes.fill(0);
        return Err(SecretError(
            "secret must be non-empty, NUL-free, and no larger than 8 KiB".to_owned(),
        ));
    }
    Ok(SecretValue { bytes })
}

#[cfg(unix)]
fn validate_file_permissions(metadata: &fs::Metadata) -> Result<(), SecretError> {
    use std::os::unix::fs::MetadataExt;

    if metadata.mode() & 0o027 != 0 {
        return Err(SecretError(
            "projected secret permissions allow group write or access by other users".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn validate_file_permissions(_metadata: &fs::Metadata) -> Result<(), SecretError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temporary_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "market-radar-secrets-{label}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn projected_secret_is_bounded_redacted_and_trimmed() {
        let root = temporary_root("read");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("alpaca-key-id");
        fs::write(&path, b"example-not-a-real-key\n").unwrap();
        restrict_permissions(&path);
        let resolver = SecretResolver::production(&root);
        let value = resolver
            .resolve(&SecretReference::ProjectedFile(path))
            .unwrap();
        assert_eq!(value.expose_utf8().unwrap(), "example-not-a-real-key");
        assert_eq!(format!("{value:?}"), "SecretValue([REDACTED])");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn production_rejects_environment_and_path_escape() {
        let root = temporary_root("reject");
        fs::create_dir_all(&root).unwrap();
        let resolver = SecretResolver::production(&root);
        assert!(
            resolver
                .resolve(&SecretReference::LocalEnvironment(
                    "MARKET_RADAR_TEST_ONLY".to_owned()
                ))
                .is_err()
        );
        assert!(
            resolver
                .resolve(&SecretReference::ProjectedFile(PathBuf::from(
                    "/definitely/outside/allowed/root"
                )))
                .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn references_are_explicit_and_validated() {
        assert_eq!(
            SecretReference::parse("env:MARKET_RADAR_ALPACA_KEY_ID").unwrap(),
            SecretReference::LocalEnvironment("MARKET_RADAR_ALPACA_KEY_ID".to_owned())
        );
        assert!(SecretReference::parse("env:lowercase").is_err());
        assert!(SecretReference::parse("plain-text-value").is_err());
        assert!(SecretReference::parse("file:relative/path").is_err());
    }

    #[test]
    fn connector_config_accepts_references_and_rejects_secret_root_escape() {
        let root = temporary_root("config");
        fs::create_dir_all(&root).unwrap();
        let config = root.join("connectors.conf");
        fs::write(
            &config,
            concat!(
                "connector_config_version=1.0.0\n",
                "alpaca.enabled=false\n",
                "alpaca.feed=sip\n",
                "alpaca.key_id_secret=file:/run/secrets/market-radar/key-id\n",
                "alpaca.secret_key_secret=file:/run/secrets/market-radar/secret-key\n",
                "alpaca.secret_root=/run/secrets/market-radar\n",
                "alpaca.allow_environment_secrets=false\n"
            ),
        )
        .unwrap();
        let parsed = ConnectorSecretConfig::load(&config).unwrap();
        assert!(!parsed.alpaca_enabled);
        assert_eq!(parsed.alpaca_feed, "sip");

        fs::write(
            &config,
            concat!(
                "connector_config_version=1.0.0\n",
                "alpaca.enabled=false\n",
                "alpaca.feed=sip\n",
                "alpaca.key_id_secret=file:/tmp/escaped\n",
                "alpaca.secret_key_secret=file:/run/secrets/market-radar/secret-key\n",
                "alpaca.secret_root=/run/secrets/market-radar\n",
                "alpaca.allow_environment_secrets=false\n"
            ),
        )
        .unwrap();
        assert!(ConnectorSecretConfig::load(&config).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_credential_request_is_strict_and_redacted_by_type() {
        let pair = AlpacaCredentialPair::parse_request(concat!(
            "MARKET-RADAR-ALPACA-CREDENTIALS/1\n",
            "key_id=PKTESTKEY12345678\n",
            "secret_key=TESTSECRET1234567890\n"
        ))
        .unwrap();
        assert_eq!(pair.key_id_utf8().unwrap(), "PKTESTKEY12345678");
        assert_eq!(pair.secret_key_utf8().unwrap(), "TESTSECRET1234567890");
        assert!(AlpacaCredentialPair::parse_request("key_id=visible").is_err());
        assert!(
            AlpacaCredentialPair::parse_request(concat!(
                "MARKET-RADAR-ALPACA-CREDENTIALS/1\n",
                "key_id=too:permissive\n",
                "secret_key=TESTSECRET1234567890\n"
            ))
            .is_err()
        );
    }

    #[test]
    fn keychain_prompt_receives_private_input_without_exposing_arguments() {
        let mut input = Vec::new();
        write_keychain_password_input(&mut input, b"opaque-pair").unwrap();
        assert_eq!(input, b"opaque-pair\n");
        assert!(!KEYCHAIN_EXPECT_SCRIPT.contains("opaque-pair"));
        assert!(KEYCHAIN_EXPECT_SCRIPT.contains("set timeout 10"));
    }

    #[cfg(unix)]
    fn restrict_permissions(path: &Path) {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    #[cfg(not(unix))]
    fn restrict_permissions(_path: &Path) {}
}
