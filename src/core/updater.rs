//! Pure-logic cross-platform self-update verifier & state machine.
//! Enforces strict SemVer, release URL allowlist prefix, RFC 8032 Ed25519 signature verification,
//! size bounds, PE `MZ` header check, and SHA-256 integrity verification.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::core::i18n::{format_update_to_version, tr, Language, UiKey};

/// Official open-source repository URL.
pub const REPO_URL: &str = "https://github.com/rinchan-hoshino/dota2-build-tracker";

/// Default open-source update base URL (GitHub Releases).
/// When compiled with `--features custom-update-channel`, reads `DBT_UPDATE_BASE_URL`
/// at compile time so private regional mirrors never pollute open-source code.
#[cfg(not(feature = "custom-update-channel"))]
pub const UPDATE_BASE_URL: &str =
    "https://github.com/rinchan-hoshino/dota2-build-tracker/releases/download/";

#[cfg(feature = "custom-update-channel")]
pub const UPDATE_BASE_URL: &str = env!("DBT_UPDATE_BASE_URL");

/// Legacy GitHub Releases prefix kept on the default open-source channel so transition manifests
/// published via GitHub's 301 redirect from `rinchan-hoshino/fulcrum` verify cleanly on both
/// v0.4.x (`fulcrum.exe`) and v0.5+ (`dbt.exe`) clients without breaking auto-updates.
#[cfg(not(feature = "custom-update-channel"))]
pub const LEGACY_UPDATE_BASE_URL: &str =
    "https://github.com/rinchan-hoshino/fulcrum/releases/download/";

/// Optional compile-time legacy prefix for private mirrors (`custom-update-channel`) during rename transition.
#[cfg(feature = "custom-update-channel")]
pub const LEGACY_UPDATE_BASE_URL: Option<&str> = option_env!("DBT_LEGACY_UPDATE_BASE_URL");

/// Public manifest endpoint polled silently after startup.
#[cfg(not(feature = "custom-update-channel"))]
pub const LATEST_MANIFEST_URL: &str =
    "https://github.com/rinchan-hoshino/dota2-build-tracker/releases/latest/download/latest.json";

#[cfg(feature = "custom-update-channel")]
pub const LATEST_MANIFEST_URL: &str = env!("DBT_LATEST_MANIFEST_URL");

/// Compile-time package version from `Cargo.toml`.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Background update check polling interval (10 minutes, check-only, never auto-downloads).
pub const UPDATE_POLL_INTERVAL_SECS: u64 = 600;

/// Sanity bounds for `dbt.exe` binary size (100 KB ..= 64 MB).
pub const MIN_EXE_SIZE: u64 = 100 * 1024;
pub const MAX_EXE_SIZE: u64 = 64 * 1024 * 1024;

/// Embedded RFC 8032 Ed25519 release verifying public key (32 bytes).
pub const RELEASE_PUBKEY: [u8; 32] = [
    0xe1, 0xbd, 0xac, 0xb2, 0xda, 0x34, 0x3a, 0x99, 0xde, 0x1b, 0x4b, 0x4b, 0xac, 0x96, 0xf7, 0x5c,
    0x27, 0x66, 0x87, 0x3d, 0x70, 0xe3, 0x43, 0xc8, 0x8a, 0x90, 0x76, 0x09, 0xbe, 0xc0, 0x4f, 0x48,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    /// Strict `MAJOR.MINOR.PATCH` parser (no leading `v`, no prerelease suffixes, no leading zeros).
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed != raw || trimmed.is_empty() {
            return Err(format!("invalid semver: {raw:?}"));
        }
        let mut parts = trimmed.split('.');
        let major_s = parts.next().ok_or_else(|| format!("invalid semver: {raw:?}"))?;
        let minor_s = parts.next().ok_or_else(|| format!("invalid semver: {raw:?}"))?;
        let patch_s = parts.next().ok_or_else(|| format!("invalid semver: {raw:?}"))?;
        if parts.next().is_some() {
            return Err(format!("invalid semver (extra segments): {raw:?}"));
        }
        let parse_seg = |seg: &str| -> Result<u64, String> {
            if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("invalid semver segment: {seg:?}"));
            }
            if seg.len() > 1 && seg.starts_with('0') {
                return Err(format!("leading zero in semver segment: {seg:?}"));
            }
            seg.parse::<u64>()
                .map_err(|_| format!("semver overflow: {seg:?}"))
        };
        Ok(Self {
            major: parse_seg(major_s)?,
            minor: parse_seg(minor_s)?,
            patch: parse_seg(patch_s)?,
        })
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseManifest {
    pub version: String,
    pub published_at: String,
    pub exe_url: String,
    pub exe_sha256: String,
    pub exe_size: u64,
    pub zip_url: String,
    pub zip_sha256: String,
    pub notes: String,
    pub signature: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestCheckOutcome {
    UpdateAvailable,
    UpToDate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    InvalidCurrentVersion(String),
    InvalidRemoteVersion(String),
    UrlNotAllowed(String),
    SizeOutOfRange(u64),
    InvalidSha256Format,
    InvalidPublicKey,
    InvalidSignatureFormat,
    SignatureMismatch,
    DowngradeRejected,
    SizeMismatch { expected: u64, actual: u64 },
    InvalidPeHeader,
    Sha256Mismatch,
    IoError(String),
}

impl VerifyError {
    /// Player-facing plain message (zero engineering jargon, zero em-dash or semicolon).
    pub fn user_message(&self) -> &'static str {
        self.user_message_i18n(Language::ZhCn)
    }

    pub fn ui_key(&self) -> UiKey {
        match self {
            VerifyError::DowngradeRejected => UiKey::UpdateAlreadyNewer,
            VerifyError::SizeMismatch { .. } | VerifyError::IoError(_) => {
                UiKey::UpdateDownloadFailed
            }
            _ => UiKey::UpdateVerifyFailed,
        }
    }

    pub fn user_message_i18n(&self, lang: Language) -> &'static str {
        tr(lang, self.ui_key())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseManifest),
    Downloading {
        received: u64,
        total: u64,
    },
    Installing,
    Failed(String),
}

impl UpdateState {
    pub fn progress_percent(&self) -> Option<u8> {
        match self {
            UpdateState::Downloading { received, total } => {
                if *total == 0 {
                    Some(0)
                } else {
                    let pct = ((*received as u128 * 100) / (*total as u128)).min(100) as u8;
                    Some(pct)
                }
            }
            _ => None,
        }
    }

    pub fn manifest(&self) -> Option<&ReleaseManifest> {
        match self {
            UpdateState::Available(m) => Some(m),
            _ => None,
        }
    }

    /// Compact footer/top-bar micro-badge text. Returns `None` when idle/up-to-date so chrome stays clean.
    pub fn short_badge_label(&self) -> Option<String> {
        self.short_badge_label_i18n(Language::ZhCn)
    }

    pub fn short_badge_label_i18n(&self, lang: Language) -> Option<String> {
        match self {
            UpdateState::Available(m) => {
                Some(format!("↑ {}", format_update_to_version(lang, &m.version)))
            }
            UpdateState::Downloading { .. } => {
                Some(format!("{}%", self.progress_percent().unwrap_or(0)))
            }
            UpdateState::Installing => Some(tr(lang, UiKey::InstallingUpdate).to_string()),
            _ => None,
        }
    }

    /// Concise status line for About / Update panel.
    pub fn drawer_status_text(&self) -> String {
        self.drawer_status_text_i18n(Language::ZhCn)
    }

    pub fn drawer_status_text_i18n(&self, lang: Language) -> String {
        match self {
            UpdateState::Idle => format!("v{CURRENT_VERSION}"),
            UpdateState::Checking => {
                format!("v{CURRENT_VERSION} · {}", tr(lang, UiKey::CheckingUpdates))
            }
            UpdateState::UpToDate => {
                format!("v{CURRENT_VERSION} · {}", tr(lang, UiKey::AboutUpToDate))
            }
            UpdateState::Available(m) => format!("v{}", m.version),
            UpdateState::Downloading { .. } => {
                format!(
                    "{} · {}%",
                    tr(lang, UiKey::DownloadingUpdate),
                    self.progress_percent().unwrap_or(0)
                )
            }
            UpdateState::Installing => tr(lang, UiKey::UpdateInstallingRestart).to_string(),
            UpdateState::Failed(msg) => msg.clone(),
        }
    }

    /// Action button text inside About / Update panel.
    pub fn drawer_button_label(&self) -> String {
        self.drawer_button_label_i18n(Language::ZhCn)
    }

    pub fn drawer_button_label_i18n(&self, lang: Language) -> String {
        match self {
            UpdateState::Available(m) => format_update_to_version(lang, &m.version),
            UpdateState::Checking => tr(lang, UiKey::CheckingUpdates).to_string(),
            UpdateState::Downloading { .. } => tr(lang, UiKey::DownloadingUpdate).to_string(),
            UpdateState::Installing => tr(lang, UiKey::InstallingUpdate).to_string(),
            _ => tr(lang, UiKey::CheckUpdates).to_string(),
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Installing
        )
    }

    /// Pure state transition for a completed update check (startup, periodic 10-min poll, or manual).
    /// Strict user-consent invariant: ALWAYS transitions to `Available(manifest)` without starting
    /// any silent download or restart, and preserves active download/install states.
    pub fn apply_check_outcome(
        &self,
        lang: Language,
        silent: bool,
        outcome: Result<Option<ReleaseManifest>, UiKey>,
    ) -> (UpdateState, Option<String>) {
        if matches!(
            self,
            UpdateState::Downloading { .. } | UpdateState::Installing
        ) {
            return (self.clone(), None);
        }
        match outcome {
            Ok(Some(manifest)) => (UpdateState::Available(manifest), None),
            Ok(None) => {
                let toast = if silent {
                    None
                } else {
                    Some(tr(lang, UiKey::AboutUpToDate).to_string())
                };
                (UpdateState::UpToDate, toast)
            }
            Err(err_key) => {
                if silent {
                    let keep = match self {
                        UpdateState::Available(m) => UpdateState::Available(m.clone()),
                        _ => UpdateState::Idle,
                    };
                    (keep, None)
                } else {
                    let msg = tr(lang, err_key).to_string();
                    (UpdateState::Failed(msg.clone()), Some(msg))
                }
            }
        }
    }
}

/// Canonical deterministic signing payload for `ReleaseManifest`.
/// NOTE: The `"fulcrum-v1"` protocol domain tag is intentionally preserved for Ed25519
/// wire compatibility with existing v0.4.x clients upgrading in-place to `dbt.exe`.
pub fn canonical_signing_payload(m: &ReleaseManifest) -> String {
    format!(
        "fulcrum-v1\n{}\n{}\n{}\n{}\n{}\n{}",
        m.version, m.exe_sha256, m.exe_size, m.exe_url, m.zip_sha256, m.zip_url
    )
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn hex_decode(hex: &str) -> Result<Vec<u8>, String> {
    let bytes = hex.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    let val = |c: u8| -> Result<u8, String> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err(format!("invalid hex char: {}", c as char)),
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        out.push((val(pair[0])? << 4) | val(pair[1])?);
    }
    Ok(out)
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex_encode(&hasher.finalize())
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn url_matches_any_prefix(url: &str, prefixes: &[&str]) -> bool {
    prefixes
        .iter()
        .any(|p| !p.is_empty() && url.starts_with(p) && url.len() > p.len())
        && !url.contains("..")
        && !url.contains('@')
        && !url.contains('?')
        && !url.contains('#')
        && !url.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
}

pub fn active_allowed_update_prefixes() -> Vec<&'static str> {
    let mut out = vec![UPDATE_BASE_URL];
    #[cfg(not(feature = "custom-update-channel"))]
    out.push(LEGACY_UPDATE_BASE_URL);
    #[cfg(feature = "custom-update-channel")]
    if let Some(legacy) = LEGACY_UPDATE_BASE_URL {
        if !legacy.is_empty() {
            out.push(legacy);
        }
    }
    out
}

pub fn is_allowed_update_url(url: &str) -> bool {
    let prefixes = active_allowed_update_prefixes();
    url_matches_any_prefix(url, &prefixes)
}

/// Validate a remote `ReleaseManifest` against an explicit list of allowed URL prefixes,
/// SemVer monotonicity, size bounds, SHA-256 format, and strict Ed25519 signature verification.
pub fn verify_manifest_with_allowed_prefixes(
    manifest: &ReleaseManifest,
    current_version: &str,
    pubkey_bytes: &[u8; 32],
    allowed_prefixes: &[&str],
) -> Result<ManifestCheckOutcome, VerifyError> {
    let cur = SemVer::parse(current_version).map_err(VerifyError::InvalidCurrentVersion)?;
    let rem = SemVer::parse(&manifest.version).map_err(VerifyError::InvalidRemoteVersion)?;

    if !url_matches_any_prefix(&manifest.exe_url, allowed_prefixes) {
        return Err(VerifyError::UrlNotAllowed(manifest.exe_url.clone()));
    }
    if !url_matches_any_prefix(&manifest.zip_url, allowed_prefixes) {
        return Err(VerifyError::UrlNotAllowed(manifest.zip_url.clone()));
    }
    if !(MIN_EXE_SIZE..=MAX_EXE_SIZE).contains(&manifest.exe_size) {
        return Err(VerifyError::SizeOutOfRange(manifest.exe_size));
    }
    if !is_valid_sha256_hex(&manifest.exe_sha256) || !is_valid_sha256_hex(&manifest.zip_sha256) {
        return Err(VerifyError::InvalidSha256Format);
    }

    let vk = VerifyingKey::from_bytes(pubkey_bytes).map_err(|_| VerifyError::InvalidPublicKey)?;
    let sig_vec =
        hex_decode(&manifest.signature).map_err(|_| VerifyError::InvalidSignatureFormat)?;
    let sig_arr: [u8; 64] = sig_vec
        .try_into()
        .map_err(|_| VerifyError::InvalidSignatureFormat)?;
    let sig = Signature::from_bytes(&sig_arr);
    let payload = canonical_signing_payload(manifest);
    vk.verify_strict(payload.as_bytes(), &sig)
        .map_err(|_| VerifyError::SignatureMismatch)?;

    if rem < cur {
        return Err(VerifyError::DowngradeRejected);
    }
    if rem == cur {
        return Ok(ManifestCheckOutcome::UpToDate);
    }
    Ok(ManifestCheckOutcome::UpdateAvailable)
}

/// Validate a remote `ReleaseManifest` against all hard security gates.
pub fn verify_manifest(
    manifest: &ReleaseManifest,
    current_version: &str,
    pubkey_bytes: &[u8; 32],
) -> Result<ManifestCheckOutcome, VerifyError> {
    let prefixes = active_allowed_update_prefixes();
    verify_manifest_with_allowed_prefixes(manifest, current_version, pubkey_bytes, &prefixes)
}

/// Verify in-memory executable bytes against expected size, PE `MZ` magic, and SHA-256.
pub fn verify_downloaded_exe(
    bytes: &[u8],
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), VerifyError> {
    let actual_size = bytes.len() as u64;
    if !(MIN_EXE_SIZE..=MAX_EXE_SIZE).contains(&expected_size) {
        return Err(VerifyError::SizeOutOfRange(expected_size));
    }
    if actual_size != expected_size {
        return Err(VerifyError::SizeMismatch {
            expected: expected_size,
            actual: actual_size,
        });
    }
    if !is_valid_sha256_hex(expected_sha256) {
        return Err(VerifyError::InvalidSha256Format);
    }
    if bytes.len() < 2 || bytes[0] != b'M' || bytes[1] != b'Z' {
        return Err(VerifyError::InvalidPeHeader);
    }
    let actual_hash = sha256_hex(bytes);
    if actual_hash != expected_sha256 {
        return Err(VerifyError::Sha256Mismatch);
    }
    Ok(())
}

/// Streaming file verification: checks size bounds, exact size, PE `MZ` header, and SHA-256.
pub fn verify_downloaded_file(
    path: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), VerifyError> {
    if !(MIN_EXE_SIZE..=MAX_EXE_SIZE).contains(&expected_size) {
        return Err(VerifyError::SizeOutOfRange(expected_size));
    }
    if !is_valid_sha256_hex(expected_sha256) {
        return Err(VerifyError::InvalidSha256Format);
    }
    let mut f = File::open(path).map_err(|e| VerifyError::IoError(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    let mut total = 0u64;
    let mut header = [0u8; 2];
    let mut header_filled = 0usize;

    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| VerifyError::IoError(e.to_string()))?;
        if n == 0 {
            break;
        }
        if header_filled < 2 {
            let take = (2 - header_filled).min(n);
            header[header_filled..header_filled + take].copy_from_slice(&buf[..take]);
            header_filled += take;
        }
        total += n as u64;
        if total > MAX_EXE_SIZE {
            return Err(VerifyError::SizeOutOfRange(total));
        }
        hasher.update(&buf[..n]);
    }

    if total != expected_size {
        return Err(VerifyError::SizeMismatch {
            expected: expected_size,
            actual: total,
        });
    }
    if header_filled < 2 || header != *b"MZ" {
        return Err(VerifyError::InvalidPeHeader);
    }
    let actual_hash = hex_encode(&hasher.finalize());
    if actual_hash != expected_sha256 {
        return Err(VerifyError::Sha256Mismatch);
    }
    Ok(())
}

/// Ensure player-visible release notes contain no engineering jargon, em-dashes, or semicolons.
pub fn validate_release_notes(notes: &str) -> Result<(), String> {
    let trimmed = notes.trim();
    if trimmed.is_empty() {
        return Err("release notes must not be empty".into());
    }
    for forbidden in ["—", "--", ";", "；", "SHA256", "SHA-256", "Ed25519", "Manifest", "manifest", "COS", "WinHTTP"] {
        if trimmed.contains(forbidden) {
            return Err(format!("release notes contain forbidden token: {forbidden}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn make_signed_manifest(
        signing_key: &SigningKey,
        version: &str,
        exe_bytes: &[u8],
    ) -> ReleaseManifest {
        let exe_sha256 = sha256_hex(exe_bytes);
        let zip_sha256 = sha256_hex(b"dummy-zip-payload");
        let mut m = ReleaseManifest {
            version: version.to_string(),
            published_at: "2026-12-26T06:00:00Z".to_string(),
            exe_url: format!("{UPDATE_BASE_URL}v{version}/dbt.exe"),
            exe_sha256,
            exe_size: exe_bytes.len() as u64,
            zip_url: format!(
                "{UPDATE_BASE_URL}v{version}/DBT-v{version}-win64-portable.zip"
            ),
            zip_sha256,
            notes: "新增后台静默检查与顶栏一键原地自动更新".to_string(),
            signature: String::new(),
        };
        let payload = canonical_signing_payload(&m);
        let sig = signing_key.sign(payload.as_bytes());
        m.signature = hex_encode(&sig.to_bytes());
        m
    }

    fn dummy_pe_bytes(len: usize) -> Vec<u8> {
        let mut data = vec![0x90u8; len];
        data[0] = b'M';
        data[1] = b'Z';
        data
    }

    #[test]
    fn semver_parse_and_ordering() {
        assert_eq!(
            SemVer::parse("0.2.0").unwrap(),
            SemVer {
                major: 0,
                minor: 2,
                patch: 0
            }
        );
        assert!(SemVer::parse("0.2.1").unwrap() > SemVer::parse("0.2.0").unwrap());
        assert!(SemVer::parse("0.10.0").unwrap() > SemVer::parse("0.2.9").unwrap());
        assert!(SemVer::parse("1.0.0").unwrap() > SemVer::parse("0.99.99").unwrap());
        assert!(SemVer::parse("v0.2.0").is_err());
        assert!(SemVer::parse("0.02.0").is_err());
        assert!(SemVer::parse("0.2").is_err());
        assert!(SemVer::parse("0.2.0-beta").is_err());
        assert!(SemVer::parse(" 0.2.0").is_err());
    }

    #[test]
    fn valid_signed_manifest_passes_and_detects_upgrade() {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        let exe = dummy_pe_bytes(256 * 1024);
        let m = make_signed_manifest(&sk, "0.2.1", &exe);

        assert_eq!(
            verify_manifest(&m, "0.2.0", &pk),
            Ok(ManifestCheckOutcome::UpdateAvailable)
        );
        assert_eq!(
            verify_manifest(&m, "0.2.1", &pk),
            Ok(ManifestCheckOutcome::UpToDate)
        );
    }

    #[test]
    fn tampered_fields_and_forged_keys_are_rejected() {
        let sk = SigningKey::from_bytes(&[9u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        let exe = dummy_pe_bytes(200 * 1024);
        let m = make_signed_manifest(&sk, "0.3.0", &exe);

        // Tamper version
        let mut t1 = m.clone();
        t1.version = "0.3.1".into();
        assert_eq!(
            verify_manifest(&t1, "0.2.0", &pk),
            Err(VerifyError::SignatureMismatch)
        );

        // Tamper exe_url
        let mut t2 = m.clone();
        t2.exe_url = format!("{UPDATE_BASE_URL}v0.3.0/evil.exe");
        assert_eq!(
            verify_manifest(&t2, "0.2.0", &pk),
            Err(VerifyError::SignatureMismatch)
        );

        // Tamper exe_sha256
        let mut t3 = m.clone();
        t3.exe_sha256 = "a".repeat(64);
        assert_eq!(
            verify_manifest(&t3, "0.2.0", &pk),
            Err(VerifyError::SignatureMismatch)
        );

        // Forged signing key
        let forged_sk = SigningKey::from_bytes(&[42u8; 32]);
        let forged_m = make_signed_manifest(&forged_sk, "0.3.0", &exe);
        assert_eq!(
            verify_manifest(&forged_m, "0.2.0", &pk),
            Err(VerifyError::SignatureMismatch)
        );
    }

    #[test]
    fn downgrade_and_disallowed_urls_and_size_bounds_rejected() {
        let sk = SigningKey::from_bytes(&[11u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        let exe = dummy_pe_bytes(200 * 1024);

        // Downgrade rejected
        let older = make_signed_manifest(&sk, "0.1.9", &exe);
        assert_eq!(
            verify_manifest(&older, "0.2.0", &pk),
            Err(VerifyError::DowngradeRejected)
        );

        // Disallowed domain rejected even if signed
        let mut bad_url = make_signed_manifest(&sk, "0.3.0", &exe);
        bad_url.exe_url = "https://evil.example.com/fulcrum/releases/v0.3.0/fulcrum.exe".into();
        bad_url.signature = hex_encode(
            &sk.sign(canonical_signing_payload(&bad_url).as_bytes())
                .to_bytes(),
        );
        assert!(matches!(
            verify_manifest(&bad_url, "0.2.0", &pk),
            Err(VerifyError::UrlNotAllowed(_))
        ));

        // Too small exe rejected
        let tiny = dummy_pe_bytes(1024);
        let tiny_m = make_signed_manifest(&sk, "0.3.0", &tiny);
        assert_eq!(
            verify_manifest(&tiny_m, "0.2.0", &pk),
            Err(VerifyError::SizeOutOfRange(1024))
        );
    }

    #[test]
    fn downloaded_exe_verification_and_file_rollback() {
        let exe = dummy_pe_bytes(150 * 1024);
        let expected_hash = sha256_hex(&exe);
        assert_eq!(
            verify_downloaded_exe(&exe, exe.len() as u64, &expected_hash),
            Ok(())
        );

        // Corrupt SHA-256
        let mut bad_hash_exe = exe.clone();
        bad_hash_exe[500] ^= 0xFF;
        assert_eq!(
            verify_downloaded_exe(&bad_hash_exe, exe.len() as u64, &expected_hash),
            Err(VerifyError::Sha256Mismatch)
        );

        // Missing MZ header
        let mut non_pe = exe.clone();
        non_pe[0] = b'X';
        let non_pe_hash = sha256_hex(&non_pe);
        assert_eq!(
            verify_downloaded_exe(&non_pe, non_pe.len() as u64, &non_pe_hash),
            Err(VerifyError::InvalidPeHeader)
        );

        // Streaming file verification + rollback cleanup on failure
        let tmp_dir = std::env::temp_dir().join("dbt_updater_unit_test");
        let _ = std::fs::create_dir_all(&tmp_dir);
        let staged = tmp_dir.join("dbt.exe.new");
        std::fs::write(&staged, &exe).unwrap();
        assert_eq!(
            verify_downloaded_file(&staged, exe.len() as u64, &expected_hash),
            Ok(())
        );

        // Simulate corrupt download -> fails check -> cleaned up
        std::fs::write(&staged, &bad_hash_exe).unwrap();
        let res = verify_downloaded_file(&staged, exe.len() as u64, &expected_hash);
        assert_eq!(res, Err(VerifyError::Sha256Mismatch));
        if res.is_err() {
            let _ = std::fs::remove_file(&staged);
        }
        assert!(!staged.exists());
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn release_notes_and_user_messages_are_clean() {
        assert!(validate_release_notes("新增后台静默检查与顶栏一键原地自动更新").is_ok());
        assert!(validate_release_notes("修复 SHA256 校验").is_err());
        assert!(validate_release_notes("优化体验 — 更快").is_err());
        assert!(validate_release_notes("更新一；更新二").is_err());

        for err in [
            VerifyError::SignatureMismatch,
            VerifyError::Sha256Mismatch,
            VerifyError::InvalidPeHeader,
            VerifyError::DowngradeRejected,
            VerifyError::SizeMismatch {
                expected: 10,
                actual: 5,
            },
        ] {
            let msg = err.user_message();
            assert!(!msg.contains("SHA"));
            assert!(!msg.contains("Ed25519"));
            assert!(!msg.contains("Manifest"));
            assert!(!msg.contains('—'));
            assert!(!msg.contains(';'));
            assert!(!msg.contains('；'));
        }
    }

    #[test]
    fn v05_rename_updater_accepts_new_dbt_and_legacy_fulcrum_transition_urls_while_blocking_evil() {
        let sk = SigningKey::from_bytes(&[0x42u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        let exe = dummy_pe_bytes(128 * 1024);

        // 1. New `dota2-build-tracker` URL verifies cleanly
        let m_new = make_signed_manifest(&sk, "0.5.0", &exe);
        assert!(m_new.exe_url.contains("/dota2-build-tracker/releases/download/"));
        assert_eq!(
            verify_manifest(&m_new, "0.4.1", &pk),
            Ok(ManifestCheckOutcome::UpdateAvailable)
        );

        // 2. Legacy `fulcrum` transition URL (GitHub 301 redirect) ALSO verifies cleanly on default channel
        #[cfg(not(feature = "custom-update-channel"))]
        {
            let mut m_legacy = m_new.clone();
            m_legacy.exe_url = format!("{LEGACY_UPDATE_BASE_URL}v0.5.0/dbt.exe");
            m_legacy.zip_url = format!("{LEGACY_UPDATE_BASE_URL}v0.5.0/DBT-v0.5.0-win64-portable.zip");
            let sig = sk.sign(canonical_signing_payload(&m_legacy).as_bytes());
            m_legacy.signature = hex_encode(&sig.to_bytes());
            assert_eq!(
                verify_manifest(&m_legacy, "0.4.1", &pk),
                Ok(ManifestCheckOutcome::UpdateAvailable)
            );
        }

        // 3. Untrusted or traversal URLs stay strictly blocked
        assert!(!is_allowed_update_url("https://evil.example.com/dbt.exe"));
        assert!(!is_allowed_update_url(&format!("{UPDATE_BASE_URL}../evil.exe")));
    }

    #[test]
    fn v071_update_labels_unified_across_all_10_languages_without_restart_copy() {
        let sk = SigningKey::from_bytes(&[0x55u8; 32]);
        let exe = dummy_pe_bytes(128 * 1024);
        let m = make_signed_manifest(&sk, "0.7.2", &exe);
        let st = UpdateState::Available(m.clone());

        assert!(!st.is_busy());
        assert_eq!(st.manifest(), Some(&m));

        // 1. No UiKey in any of the 10 languages may mention legacy "重启更新" / "Restart to Update"
        for lang in Language::ALL {
            for &key in UiKey::ALL {
                let text = tr(lang, key);
                assert!(
                    !text.contains("重启更新")
                        && !text.contains("重啟更新")
                        && !text.contains("Restart to Update"),
                    "legacy restart copy leaked in {lang:?} / {key:?}: {text:?}"
                );
            }
            let btn = st.drawer_button_label_i18n(lang);
            let badge = st.short_badge_label_i18n(lang).expect("Available badge");
            assert!(btn.contains("v0.7.2"), "{lang:?} drawer button missing version: {btn:?}");
            assert!(badge.contains("v0.7.2"), "{lang:?} badge missing version: {badge:?}");
            for forbidden in ["重启更新", "重啟更新", "Restart to Update", "立即更新", "Update Now"] {
                assert!(!btn.contains(forbidden), "{lang:?} drawer button has forbidden {forbidden:?}: {btn:?}");
                assert!(!badge.contains(forbidden), "{lang:?} badge has forbidden {forbidden:?}: {badge:?}");
            }
        }

        // 2. Exact match assertions for zh-CN, zh-TW, and en-US
        assert_eq!(st.drawer_button_label_i18n(Language::ZhCn), "更新到 v0.7.2");
        assert_eq!(st.drawer_button_label_i18n(Language::ZhTw), "更新至 v0.7.2");
        assert_eq!(st.drawer_button_label_i18n(Language::EnUs), "Update to v0.7.2");
        assert_eq!(
            st.short_badge_label_i18n(Language::ZhCn).as_deref(),
            Some("↑ 更新到 v0.7.2")
        );
        assert_eq!(
            st.short_badge_label_i18n(Language::EnUs).as_deref(),
            Some("↑ Update to v0.7.2")
        );
    }

    #[test]
    fn v070_periodic_update_check_surfaces_in_place_prompt_without_auto_download() {
        assert_eq!(UPDATE_POLL_INTERVAL_SECS, 600);
        let sk = SigningKey::from_bytes(&[0x66u8; 32]);
        let exe = dummy_pe_bytes(128 * 1024);
        let m = make_signed_manifest(&sk, "0.7.2", &exe);

        // 1. Silent background poll discovers new version -> Available (NEVER Downloading)
        let (st, toast) = UpdateState::Idle.apply_check_outcome(
            Language::ZhCn,
            true,
            Ok(Some(m.clone())),
        );
        assert_eq!(st, UpdateState::Available(m.clone()));
        assert!(toast.is_none());
        assert!(!st.is_busy());
        assert_eq!(
            st.short_badge_label_i18n(Language::ZhCn).as_deref(),
            Some("↑ 更新到 v0.7.2")
        );

        // 2. Subsequent silent network error preserves Available state without noisy error toast
        let (st2, toast2) = st.apply_check_outcome(
            Language::ZhCn,
            true,
            Err(UiKey::UpdateErrNetworkTimeout),
        );
        assert_eq!(st2, UpdateState::Available(m.clone()));
        assert!(toast2.is_none());

        // 3. Active download is never overwritten by a periodic check tick
        let dl = UpdateState::Downloading {
            received: 40,
            total: 100,
        };
        let (st3, _) = dl.apply_check_outcome(Language::EnUs, true, Ok(Some(m.clone())));
        assert_eq!(st3, dl);

        // 4. Manual check up-to-date produces a toast, silent check does not
        let (st4, toast4) =
            UpdateState::Checking.apply_check_outcome(Language::EnUs, true, Ok(None));
        assert_eq!(st4, UpdateState::UpToDate);
        assert!(toast4.is_none());
        let (st5, toast5) =
            UpdateState::Checking.apply_check_outcome(Language::EnUs, false, Ok(None));
        assert_eq!(st5, UpdateState::UpToDate);
        assert!(toast5.is_some());
        assert_eq!(st.drawer_button_label_i18n(Language::ZhCn), "更新到 v0.7.2");
        assert_eq!(st.drawer_button_label_i18n(Language::EnUs), "Update to v0.7.2");
    }
}
