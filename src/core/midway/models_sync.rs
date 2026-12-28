//! Offline PP-OCRv6 model pack verification & atomic extraction (`midway-models-v1.zip`).
//! Strictly locked to the configured release allowlist (`UPDATE_BASE_URL`).

use crate::core::midway::ocr_nn::{
    has_all_models, DET_MODEL_FILE, LETTERS_FILE, REC_MODEL_FILE,
};
use crate::core::updater::UPDATE_BASE_URL;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// Default open-source GitHub Releases URL for `midway-models-v1.zip`.
/// When compiled with `--features custom-update-channel`, reads `FULCRUM_MODELS_URL` at compile time.
#[cfg(not(feature = "custom-update-channel"))]
pub const MIDWAY_MODELS_URL: &str =
    "https://github.com/rinchan-hoshino/fulcrum/releases/download/models-v1/midway-models-v1.zip";

#[cfg(feature = "custom-update-channel")]
pub const MIDWAY_MODELS_URL: &str = env!("FULCRUM_MODELS_URL");

/// Expected lowercase hex SHA-256 of deterministic `midway-models-v1.zip` produced by `xtask build-models-pack`.
pub const MIDWAY_MODELS_SHA256: &str =
    "460525a1771c162ff71dff4cf3f967e611eb38bdfd9456b5d41b9670eb41800b";

/// Allowed files inside `midway-models-v1.zip` (strict allowlist prevents path traversal / junk files).
pub const ALLOWED_MODEL_FILES: [&str; 4] = [
    DET_MODEL_FILE,
    REC_MODEL_FILE,
    LETTERS_FILE,
    "NOTICE.md",
];

/// Sanity bounds for `midway-models-v1.zip` download size (5 MB ..= 80 MB).
pub const MIN_MODELS_ZIP_SIZE: usize = 5 * 1024 * 1024;
pub const MAX_MODELS_ZIP_SIZE: usize = 80 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSyncStatus {
    Ready,
    Syncing,
    Missing,
    Failed,
}

/// Validate that a model pack URL strictly resides under `UPDATE_BASE_URL`.
pub fn validate_models_url(url: &str) -> Result<(), String> {
    if !url.starts_with(UPDATE_BASE_URL) {
        return Err(format!(
            "model pack URL outside release allowlist: {url}"
        ));
    }
    if url.contains("..") {
        return Err("model pack URL contains path traversal".into());
    }
    Ok(())
}

/// Compute lowercase hex SHA-256 of raw bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Verify SHA-256 of `zip_bytes` against `expected_sha256` and atomically extract allowed model files
/// into `target_dir` (writes `.tmp` files first, then renames into place).
pub fn verify_and_extract_models_zip(
    zip_bytes: &[u8],
    expected_sha256: &str,
    target_dir: &Path,
) -> Result<PathBuf, String> {
    let actual = sha256_hex(zip_bytes);
    if !actual.eq_ignore_ascii_case(expected_sha256.trim()) {
        return Err(format!(
            "midway-models-v1.zip SHA-256 mismatch: expected {}, got {}",
            expected_sha256.trim(),
            actual
        ));
    }

    fs::create_dir_all(target_dir)
        .map_err(|e| format!("create models dir {}: {e}", target_dir.display()))?;

    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| format!("open models zip: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("read zip entry #{i}: {e}"))?;
        let name = entry.name().to_string();
        if !ALLOWED_MODEL_FILES.contains(&name.as_str()) {
            return Err(format!("unexpected file inside models zip: {name:?}"));
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("extract {name}: {e}"))?;
        let final_path = target_dir.join(&name);
        let tmp_path = target_dir.join(format!("{name}.tmp"));
        fs::write(&tmp_path, &buf)
            .map_err(|e| format!("write {}: {e}", tmp_path.display()))?;
        fs::rename(&tmp_path, &final_path)
            .map_err(|e| format!("rename {} -> {}: {e}", tmp_path.display(), final_path.display()))?;
    }

    if !has_all_models(target_dir) {
        return Err("extracted models zip is missing required PP-OCRv6 files".into());
    }
    Ok(target_dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn release_url_allowlist_enforced() {
        assert!(validate_models_url(MIDWAY_MODELS_URL).is_ok());
        assert!(validate_models_url("https://evil.example.com/midway-models-v1.zip").is_err());
        assert!(validate_models_url(&format!("{UPDATE_BASE_URL}../secret.zip")).is_err());
    }

    #[test]
    fn verify_and_extract_roundtrip_and_tamper_rejection() {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, content) in [
                (DET_MODEL_FILE, b"det-dummy".as_slice()),
                (REC_MODEL_FILE, b"rec-dummy".as_slice()),
                (LETTERS_FILE, b"a\nb\n".as_slice()),
                ("NOTICE.md", b"Apache 2.0".as_slice()),
            ] {
                zw.start_file(name, opts).unwrap();
                zw.write_all(content).unwrap();
            }
            zw.finish().unwrap();
        }
        let zip_bytes = cursor.into_inner();
        let good_sha = sha256_hex(&zip_bytes);

        let tmp_dir = std::env::temp_dir().join(format!(
            "fulcrum_models_sync_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);

        // Tampered hash must fail
        assert!(verify_and_extract_models_zip(&zip_bytes, "0000", &tmp_dir).is_err());

        // Valid hash extracts cleanly
        let extracted = verify_and_extract_models_zip(&zip_bytes, &good_sha, &tmp_dir)
            .expect("valid zip must extract");
        assert!(has_all_models(&extracted));
        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
