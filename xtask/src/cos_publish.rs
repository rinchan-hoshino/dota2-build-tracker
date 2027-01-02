//! Pure-Rust Ed25519 keygen & Tencent Cloud COS XML API V5 publisher (`xtask publish-cos`).
//! Never prints secret keys, seed hex, or authorization headers to stdout/stderr.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ed25519_dalek::{Signer, SigningKey};
use crate::{verify_windows_release_pe, verify_windows_release_pe_bytes, ReleaseChannel};
use dbt::core::updater::{
    canonical_signing_payload, hex_decode, hex_encode, sha256_hex, validate_release_notes,
    verify_manifest, verify_manifest_with_allowed_prefixes, ManifestCheckOutcome, ReleaseManifest,
    CURRENT_VERSION, LATEST_MANIFEST_URL, RELEASE_PUBKEY, UPDATE_BASE_URL,
};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::{Digest as Sha1Digest, Sha1};

type HmacSha1 = Hmac<Sha1>;

fn cos_env_path() -> PathBuf {
    std::env::var("DBT_COS_ENV")
        .or_else(|_| std::env::var("FULCRUM_COS_ENV"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".secrets/cos.env"))
}

fn ed25519_key_path() -> PathBuf {
    std::env::var("DBT_SIGNING_KEY")
        .or_else(|_| std::env::var("FULCRUM_SIGNING_KEY"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".secrets/dbt-ed25519.json"))
}

#[derive(Debug, Serialize, Deserialize)]
struct Ed25519KeyFile {
    purpose: String,
    seed_hex: String,
    pubkey_hex: String,
}

struct CosConfig {
    secret_id: String,
    secret_key: String,
    host: String,
}

impl CosConfig {
    fn load(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path).map_err(|e| {
            format!(
                "Failed to read COS credentials file {} (set DBT_COS_ENV): {e}",
                path.display()
            )
        })?;
        let mut secret_id = None;
        let mut secret_key = None;
        let mut host = None;
        let mut bucket = None;
        let mut region = None;

        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let sep = trimmed.find(':').or_else(|| trimmed.find('='));
            if let Some(idx) = sep {
                let k = trimmed[..idx].trim();
                let v = trimmed[idx + 1..].trim().trim_matches('"').to_string();
                match k {
                    "SecretId" => secret_id = Some(v),
                    "SecretKey" => secret_key = Some(v),
                    "Host" | "Endpoint" => host = Some(v),
                    "Bucket" => bucket = Some(v),
                    "Region" => region = Some(v),
                    _ => {}
                }
            }
        }

        let resolved_host = match (host, bucket, region) {
            (Some(h), _, _) => h,
            (None, Some(b), Some(r)) => format!("{b}.cos.{r}.myqcloud.com"),
            _ => return Err("Missing Host (or Bucket+Region) in COS env".into()),
        };

        let cfg = Self {
            secret_id: secret_id.ok_or("Missing SecretId in COS env")?,
            secret_key: secret_key.ok_or("Missing SecretKey in COS env")?,
            host: resolved_host,
        };
        let expected_host_prefix = format!("https://{}/", cfg.host);
        if !UPDATE_BASE_URL.starts_with(&expected_host_prefix) {
            return Err(format!(
                "COS host mismatch: UPDATE_BASE_URL ({UPDATE_BASE_URL}) does not start with {expected_host_prefix}"
            ));
        }
        Ok(cfg)
    }

    fn host(&self) -> String {
        self.host.clone()
    }
}

/// Ensure the Ed25519 signing key file (`FULCRUM_SIGNING_KEY`) exists with `0600` permissions.
/// Prints ONLY the public key hex and Rust byte array snippet (never prints `seed_hex`).
pub fn cmd_init_signing_key() -> Result<(), String> {
    let key_path = ed25519_key_path();
    let key_file = ensure_ed25519_keypair(&key_path)?;
    let pk_bytes = hex_decode(&key_file.pubkey_hex)?;
    println!("Ed25519 signing key ready at {}", key_path.display());
    println!("pubkey_hex: {}", key_file.pubkey_hex);
    print!("RELEASE_PUBKEY bytes: [");
    for (i, b) in pk_bytes.iter().enumerate() {
        if i > 0 {
            print!(", ");
        }
        print!("0x{b:02x}");
    }
    println!("]");
    Ok(())
}

/// Read an existing Ed25519 key JSON file without creating one on disk.
fn read_ed25519_keyfile(path: &Path) -> Result<Ed25519KeyFile, String> {
    if !path.is_file() {
        return Err(format!(
            "Signing key file missing at {} (set DBT_SIGNING_KEY to the release signing key JSON path)",
            path.display()
        ));
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("Invalid key JSON at {}: {e}", path.display()))
}

/// Load an existing Ed25519 signing key and verify its derived public key matches `RELEASE_PUBKEY`.
/// Never generates a new key file if missing.
fn load_verified_signing_key(path: &Path) -> Result<SigningKey, String> {
    let key_file = read_ed25519_keyfile(path)?;
    let seed_vec = hex_decode(&key_file.seed_hex)?;
    let seed_arr: [u8; 32] = seed_vec
        .try_into()
        .map_err(|_| "Invalid 32-byte Ed25519 seed_hex")?;
    let signing_key = SigningKey::from_bytes(&seed_arr);
    let derived_pub = signing_key.verifying_key().to_bytes();

    if derived_pub != RELEASE_PUBKEY {
        return Err(format!(
            "Signing key public key mismatch at {}: derived pubkey_hex={} does not match embedded RELEASE_PUBKEY ({})",
            path.display(),
            hex_encode(&derived_pub),
            hex_encode(&RELEASE_PUBKEY),
        ));
    }
    Ok(signing_key)
}

fn ensure_ed25519_keypair(path: &Path) -> Result<Ed25519KeyFile, String> {
    if path.is_file() {
        return read_ed25519_keyfile(path);
    }

    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|e| format!("getrandom failed: {e}"))?;
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key();

    let key_file = Ed25519KeyFile {
        purpose: "Dota 2 Build Tracker (DBT) official RFC 8032 Ed25519 release signing keypair".into(),
        seed_hex: hex_encode(&seed),
        pubkey_hex: hex_encode(&vk.to_bytes()),
    };
    let json = serde_json::to_string_pretty(&key_file).map_err(|e| e.to_string())?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("Failed to create {}: {e}", path.display()))?;
        f.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
        f.write_all(b"\n").map_err(|e| e.to_string())?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }

    #[cfg(not(unix))]
    {
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("Failed to create {}: {e}", path.display()))?;
        f.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
        f.write_all(b"\n").map_err(|e| e.to_string())?;
    }

    Ok(key_file)
}

fn hmac_sha1_hex(key: &[u8], msg: &[u8]) -> String {
    let mut mac = HmacSha1::new_from_slice(key).expect("HMAC accepts any key size");
    mac.update(msg);
    hex_encode(&mac.finalize().into_bytes())
}

fn sha1_hex(data: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(data);
    hex_encode(&hasher.finalize())
}

/// Build Tencent Cloud COS XML API V5 Authorization header for `PUT /<object_key>`.
fn build_cos_put_auth(cfg: &CosConfig, object_key: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let start = now.saturating_sub(60);
    let end = now + 600;
    let key_time = format!("{start};{end}");
    let sign_key = hmac_sha1_hex(cfg.secret_key.as_bytes(), key_time.as_bytes());

    let host = cfg.host();
    let http_headers = format!("host={host}");
    let http_string = format!("put\n/{object_key}\n\n{http_headers}\n");
    let string_to_sign = format!("sha1\n{key_time}\n{}\n", sha1_hex(http_string.as_bytes()));
    let signature = hmac_sha1_hex(sign_key.as_bytes(), string_to_sign.as_bytes());

    format!(
        "q-sign-algorithm=sha1&q-ak={}&q-sign-time={key_time}&q-key-time={key_time}&q-header-list=host&q-url-param-list=&q-signature={signature}",
        cfg.secret_id
    )
}

fn format_utc_rfc3339(now_secs: u64) -> String {
    let days = (now_secs / 86_400) as i64;
    let rem = now_secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil_from_days algorithm (days since 1970-01-01)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn cos_put_object(
    agent: &ureq::Agent,
    cfg: &CosConfig,
    object_key: &str,
    content_type: &str,
    cache_control: Option<&str>,
    body: &[u8],
) -> Result<(), String> {
    let host = cfg.host();
    let url = format!("https://{host}/{object_key}");
    let auth = build_cos_put_auth(cfg, object_key);

    let mut req = agent
        .put(&url)
        .set("Host", &host)
        .set("Authorization", &auth)
        .set("Content-Type", content_type)
        .set("x-cos-acl", "public-read");
    if let Some(cc) = cache_control {
        req = req.set("Cache-Control", cc);
    }

    match req.send_bytes(body) {
        Ok(resp) => {
            if (200..300).contains(&resp.status()) {
                Ok(())
            } else {
                Err(format!(
                    "COS PUT {object_key} failed with HTTP {}",
                    resp.status()
                ))
            }
        }
        Err(ureq::Error::Status(code, resp)) => {
            let err_body = resp.into_string().unwrap_or_default();
            Err(format!(
                "COS PUT {object_key} returned HTTP {code}: {}",
                err_body.chars().take(240).collect::<String>()
            ))
        }
        Err(e) => Err(format!("COS PUT {object_key} transport error: {e}")),
    }
}

fn verify_public_get(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let resp = agent
        .get(url)
        .set("Cache-Control", "no-cache")
        .call()
        .map_err(|e| format!("GET {url} failed: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("GET {url} returned HTTP {}", resp.status()));
    }
    let mut buf = Vec::new();
    resp.into_reader()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Read body from {url} failed: {e}"))?;
    Ok(buf)
}

/// Publish `dbt.exe`, portable ZIP, and signed `latest.json` to personal Tencent Cloud COS,
/// then perform live GET verification on all 3 public URLs.
pub fn cmd_publish_cos(
    root: &Path,
    args: &[String],
    package_fn: fn(&[String]) -> Result<(), String>,
) -> Result<(), String> {
    let mut notes = String::new();
    let mut exe_path = root
        .join("target")
        .join("x86_64-pc-windows-msvc")
        .join("release")
        .join("dbt.exe");
    let mut out_dir = root.join("dist");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--notes" => {
                if let Some(n) = args.get(i + 1) {
                    notes = n.clone();
                    i += 2;
                    continue;
                }
            }
            "--exe" => {
                if let Some(p) = args.get(i + 1) {
                    exe_path = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--out" => {
                if let Some(p) = args.get(i + 1) {
                    out_dir = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }

    if notes.trim().is_empty() {
        return Err("Missing required --notes \"<player-readable release notes>\"".into());
    }
    validate_release_notes(&notes)?;

    if !exe_path.is_file() {
        return Err(format!(
            "Release binary not found at {} (run `cargo xwin build --release --target x86_64-pc-windows-msvc --features custom-update-channel` first)",
            exe_path.display()
        ));
    }

    // Step 0: Load COS credentials & enforce COS channel compile-time config + hard PE gate FIRST
    let cos_env = cos_env_path();
    let cos_cfg = CosConfig::load(&cos_env).map_err(|e| {
        format!(
            "{e} (ensure xtask is built with `--features custom-update-channel` and DBT_UPDATE_BASE_URL / DBT_LATEST_MANIFEST_URL / DBT_MODELS_URL)"
        )
    })?;
    let cos_host_prefix = format!("https://{}/", cos_cfg.host());
    let cos_prefix = UPDATE_BASE_URL
        .strip_prefix(&cos_host_prefix)
        .ok_or_else(|| {
            format!(
                "UPDATE_BASE_URL ({UPDATE_BASE_URL}) does not match COS host prefix ({cos_host_prefix})"
            )
        })?
        .trim_end_matches('/');
    if cos_prefix != "dbt" {
        return Err(format!(
            "Refusing to publish COS primary release under prefix `{cos_prefix}` (expected `dbt` so both `dbt/latest.json` and legacy `fulcrum/latest.json` bridge stay in lockstep)"
        ));
    }
    let expected_manifest_url = format!("{UPDATE_BASE_URL}latest.json");
    if LATEST_MANIFEST_URL != expected_manifest_url {
        return Err(format!(
            "LATEST_MANIFEST_URL mismatch: compiled `{LATEST_MANIFEST_URL}` != expected `{expected_manifest_url}`"
        ));
    }
    let models_url = dbt::core::midway::models_sync::MIDWAY_MODELS_URL;
    let expected_models_url = format!("{UPDATE_BASE_URL}midway-models-v1.zip");
    if models_url != expected_models_url {
        return Err(format!(
            "MIDWAY_MODELS_URL mismatch (would cause COS 403): compiled `{models_url}` != expected `{expected_models_url}`"
        ));
    }

    // Mandatory pre-publish COS PE hard gate (PE64 + DXBC >= 14 + strict COS channel isolation)
    let raw_exe_preview = fs::read(&exe_path).map_err(|e| e.to_string())?;
    let pe_report = verify_windows_release_pe_bytes(
        &raw_exe_preview,
        ReleaseChannel::Cos,
        Some(LATEST_MANIFEST_URL),
        Some(UPDATE_BASE_URL),
        Some(models_url),
    )
    .map_err(|e| format!("COS pre-publish PE gate failed for {}: {e}", exe_path.display()))?;
    println!(
        "COS PE gate passed: exe={}, dxbc={} (vs={}, ps={}), manifests={:?}",
        exe_path.display(),
        pe_report.dxbc_total,
        pe_report.dxbc_vertex,
        pe_report.dxbc_pixel,
        pe_report.latest_json_urls
    );

    // Step 1: Ensure portable ZIP is freshly packaged under COS channel
    let pkg_args = vec![
        "--exe".to_string(),
        exe_path.to_string_lossy().to_string(),
        "--out".to_string(),
        out_dir.to_string_lossy().to_string(),
        "--channel".to_string(),
        "cos".to_string(),
        "--expected-manifest-url".to_string(),
        LATEST_MANIFEST_URL.to_string(),
        "--expected-base-url".to_string(),
        UPDATE_BASE_URL.to_string(),
    ];
    package_fn(&pkg_args)?;

    let version = CURRENT_VERSION;
    let zip_name = format!("DBT-v{version}-win64-portable.zip");
    let zip_path = out_dir.join(&zip_name);
    if !zip_path.is_file() {
        return Err(format!("Expected portable ZIP missing at {}", zip_path.display()));
    }

    // Step 2: Load and verify Ed25519 signing key (never auto-generate during release)
    let key_path = ed25519_key_path();
    let signing_key = load_verified_signing_key(&key_path)?;

    // Step 3: Read artifacts & compute SHA-256
    let exe_bytes = raw_exe_preview;
    let zip_bytes = fs::read(&zip_path).map_err(|e| e.to_string())?;
    let exe_sha256 = sha256_hex(&exe_bytes);
    let zip_sha256 = sha256_hex(&zip_bytes);
    let exe_size = exe_bytes.len() as u64;

    let exe_key = format!("{cos_prefix}/releases/v{version}/dbt.exe");
    let zip_key = format!("{cos_prefix}/releases/v{version}/{zip_name}");
    let models_key = models_url
        .strip_prefix(&cos_host_prefix)
        .ok_or_else(|| format!("models_url `{models_url}` outside COS host prefix"))?
        .to_string();
    let manifest_key = format!("{cos_prefix}/latest.json");

    let exe_url = format!("{UPDATE_BASE_URL}releases/v{version}/dbt.exe");
    let zip_url = format!("{UPDATE_BASE_URL}releases/v{version}/{zip_name}");
    let manifest_url = format!("{UPDATE_BASE_URL}latest.json");

    // Verify deterministic `dist/midway-models-v1.zip` exists and matches baked SHA-256
    let models_zip_path = root.join("dist").join("midway-models-v1.zip");
    if !models_zip_path.is_file() {
        return Err(format!(
            "Missing {} — run `cargo run --release -p xtask -- build-models-pack` first",
            models_zip_path.display()
        ));
    }
    let models_bytes = fs::read(&models_zip_path).map_err(|e| e.to_string())?;
    let models_sha256 = sha256_hex(&models_bytes);
    if !models_sha256.eq_ignore_ascii_case(dbt::core::midway::models_sync::MIDWAY_MODELS_SHA256)
    {
        return Err(format!(
            "dist/midway-models-v1.zip SHA-256 mismatch: local={} vs baked MIDWAY_MODELS_SHA256={}",
            models_sha256,
            dbt::core::midway::models_sync::MIDWAY_MODELS_SHA256
        ));
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let published_at = format_utc_rfc3339(now_secs);

    let manifest = build_signed_manifest(
        version,
        &published_at,
        &exe_url,
        &exe_sha256,
        exe_size,
        &zip_url,
        &zip_sha256,
        &notes,
        &signing_key,
    );

    // Self-verify signed manifest against embedded RELEASE_PUBKEY before uploading
    let local_check = verify_manifest(&manifest, "0.0.1", &RELEASE_PUBKEY)
        .map_err(|e| format!("Local manifest self-verification failed: {e:?}"))?;
    assert_eq!(local_check, ManifestCheckOutcome::UpdateAvailable);

    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;

    // Legacy v0.4.x COS bridge: static COS buckets have no GitHub 301 redirect, and installed
    // v0.4.1 COS binaries strictly allow only `https://<host>/fulcrum/`. When publishing under a
    // new prefix (e.g. `dbt`), dual-publish the exact same `dbt.exe`/zip and an independently
    // signed `fulcrum/latest.json` so existing v0.4.1 COS users upgrade in-place with zero breakage.
    let need_legacy_cos_bridge = cos_prefix != "fulcrum";
    let legacy_cos_base = format!("https://{}/fulcrum/", cos_cfg.host());
    let legacy_exe_key = format!("fulcrum/releases/v{version}/dbt.exe");
    let legacy_zip_key = format!("fulcrum/releases/v{version}/{zip_name}");
    let legacy_manifest_key = "fulcrum/latest.json";
    let legacy_exe_url = format!("{legacy_cos_base}releases/v{version}/dbt.exe");
    let legacy_zip_url = format!("{legacy_cos_base}releases/v{version}/{zip_name}");
    let legacy_manifest_url = format!("{legacy_cos_base}latest.json");
    let legacy_manifest_json = if need_legacy_cos_bridge {
        let bridge = build_signed_manifest(
            version,
            &published_at,
            &legacy_exe_url,
            &exe_sha256,
            exe_size,
            &legacy_zip_url,
            &zip_sha256,
            &notes,
            &signing_key,
        );
        // Simulate exact v0.4.1 COS client verification (strict single `https://<host>/fulcrum/` prefix)
        let v041_check = verify_manifest_with_allowed_prefixes(
            &bridge,
            "0.4.1",
            &RELEASE_PUBKEY,
            &[legacy_cos_base.as_str()],
        )
        .map_err(|e| format!("Legacy v0.4.1 COS bridge manifest verification failed: {e:?}"))?;
        assert!(matches!(
            v041_check,
            ManifestCheckOutcome::UpdateAvailable | ManifestCheckOutcome::UpToDate
        ));
        Some(serde_json::to_vec_pretty(&bridge).map_err(|e| e.to_string())?)
    } else {
        None
    };

    // Step 4: Upload exe, zip, and latest.json to COS
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(120))
        .user_agent(&format!("DBT-Publisher/{version}"))
        .build();

    println!(
        "Uploading dbt.exe ({:.2} MB) -> {exe_url}",
        exe_size as f64 / (1024.0 * 1024.0)
    );
    cos_put_object(
        &agent,
        &cos_cfg,
        &exe_key,
        "application/octet-stream",
        Some("public, max-age=31536000, immutable"),
        &exe_bytes,
    )?;

    println!(
        "Uploading {zip_name} ({:.2} MB) -> {zip_url}",
        zip_bytes.len() as f64 / (1024.0 * 1024.0)
    );
    cos_put_object(
        &agent,
        &cos_cfg,
        &zip_key,
        "application/zip",
        Some("public, max-age=31536000, immutable"),
        &zip_bytes,
    )?;

    println!(
        "Uploading midway-models-v1.zip ({:.2} MB, SHA-256 verified) -> {models_url}",
        models_bytes.len() as f64 / (1024.0 * 1024.0)
    );
    cos_put_object(
        &agent,
        &cos_cfg,
        &models_key,
        "application/zip",
        Some("public, max-age=31536000, immutable"),
        &models_bytes,
    )?;

    println!("Uploading signed latest.json -> {manifest_url}");
    cos_put_object(
        &agent,
        &cos_cfg,
        &manifest_key,
        "application/json; charset=utf-8",
        Some("no-cache, max-age=0"),
        &manifest_json,
    )?;

    if let Some(ref bridge_json) = legacy_manifest_json {
        println!(
            "Dual-publishing v0.4.x COS bridge -> {legacy_exe_url}, {legacy_zip_url}, {legacy_manifest_url}"
        );
        cos_put_object(
            &agent,
            &cos_cfg,
            &legacy_exe_key,
            "application/octet-stream",
            Some("public, max-age=31536000, immutable"),
            &exe_bytes,
        )?;
        cos_put_object(
            &agent,
            &cos_cfg,
            &legacy_zip_key,
            "application/zip",
            Some("public, max-age=31536000, immutable"),
            &zip_bytes,
        )?;
        cos_put_object(
            &agent,
            &cos_cfg,
            legacy_manifest_key,
            "application/json; charset=utf-8",
            Some("no-cache, max-age=0"),
            bridge_json,
        )?;
    }

    // Step 5: Live public GET verification for all 3 URLs
    println!("Verifying public COS downloads...");

    let remote_exe = verify_public_get(&agent, &exe_url)?;
    let remote_exe_sha = sha256_hex(&remote_exe);
    if remote_exe.len() as u64 != exe_size || remote_exe_sha != exe_sha256 {
        return Err(format!(
            "Remote exe verification mismatch! size={} (expected {}), sha256={} (expected {})",
            remote_exe.len(),
            exe_size,
            remote_exe_sha,
            exe_sha256
        ));
    }
    verify_windows_release_pe_bytes(
        &remote_exe,
        ReleaseChannel::Cos,
        Some(LATEST_MANIFEST_URL),
        Some(UPDATE_BASE_URL),
        Some(models_url),
    )
    .map_err(|e| format!("Remote COS exe failed PE hard gate: {e}"))?;
    println!("  [OK] {exe_url} (HTTP 200, {exe_size} bytes, SHA-256 + DXBC + COS channel verified)");

    let remote_zip = verify_public_get(&agent, &zip_url)?;
    let remote_zip_sha = sha256_hex(&remote_zip);
    if remote_zip.len() != zip_bytes.len() || remote_zip_sha != zip_sha256 {
        return Err(format!(
            "Remote zip verification mismatch! sha256={} (expected {})",
            remote_zip_sha, zip_sha256
        ));
    }
    println!(
        "  [OK] {zip_url} (HTTP 200, {} bytes, SHA-256 verified)",
        remote_zip.len()
    );

    let remote_models = verify_public_get(&agent, models_url)?;
    let remote_models_sha = sha256_hex(&remote_models);
    if remote_models.len() != models_bytes.len() || remote_models_sha != models_sha256 {
        return Err(format!(
            "Remote midway-models-v1.zip verification mismatch! sha256={} (expected {})",
            remote_models_sha, models_sha256
        ));
    }
    println!(
        "  [OK] {models_url} (HTTP 200, {} bytes, SHA-256 verified)",
        remote_models.len()
    );

    let bust_url = format!("{manifest_url}?_v={now_secs}");
    let remote_manifest_bytes = verify_public_get(&agent, &bust_url)?;
    let remote_manifest: ReleaseManifest = serde_json::from_slice(&remote_manifest_bytes)
        .map_err(|e| format!("Remote latest.json parse failed: {e}"))?;
    verify_manifest(&remote_manifest, "0.0.1", &RELEASE_PUBKEY)
        .map_err(|e| format!("Remote latest.json Ed25519 verify failed: {e:?}"))?;
    if remote_manifest.version != version || remote_manifest.exe_sha256 != exe_sha256 {
        return Err("Remote latest.json content mismatch with published release".into());
    }
    println!(
        "  [OK] {manifest_url} (HTTP 200, v{}, Ed25519 signature verified)",
        remote_manifest.version
    );

    if need_legacy_cos_bridge {
        let remote_bridge_exe = verify_public_get(&agent, &legacy_exe_url)?;
        if remote_bridge_exe.len() as u64 != exe_size
            || sha256_hex(&remote_bridge_exe) != exe_sha256
        {
            return Err("Remote legacy COS bridge exe mismatch".into());
        }
        let bridge_bust = format!("{legacy_manifest_url}?_v={now_secs}");
        let remote_bridge_bytes = verify_public_get(&agent, &bridge_bust)?;
        let remote_bridge: ReleaseManifest = serde_json::from_slice(&remote_bridge_bytes)
            .map_err(|e| format!("Remote legacy COS bridge latest.json parse failed: {e}"))?;
        verify_manifest_with_allowed_prefixes(
            &remote_bridge,
            "0.0.1",
            &RELEASE_PUBKEY,
            &[legacy_cos_base.as_str()],
        )
        .map_err(|e| format!("Remote legacy COS bridge Ed25519 verify failed: {e:?}"))?;
        println!(
            "  [OK] {legacy_manifest_url} (HTTP 200, v{}, v0.4.x COS bridge verified)",
            remote_bridge.version
        );
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_signed_manifest(
    version: &str,
    published_at: &str,
    exe_url: &str,
    exe_sha256: &str,
    exe_size: u64,
    zip_url: &str,
    zip_sha256: &str,
    notes: &str,
    signing_key: &SigningKey,
) -> ReleaseManifest {
    let mut manifest = ReleaseManifest {
        version: version.to_string(),
        published_at: published_at.to_string(),
        exe_url: exe_url.to_string(),
        exe_sha256: exe_sha256.to_string(),
        exe_size,
        zip_url: zip_url.to_string(),
        zip_sha256: zip_sha256.to_string(),
        notes: notes.to_string(),
        signature: String::new(),
    };
    let payload = canonical_signing_payload(&manifest);
    let sig = signing_key.sign(payload.as_bytes());
    manifest.signature = hex_encode(&sig.to_bytes());
    manifest
}

const GITHUB_NEW_RELEASE_BASE: &str =
    "https://github.com/rinchan-hoshino/dota2-build-tracker/releases/download/";
const GITHUB_LEGACY_RELEASE_BASE: &str =
    "https://github.com/rinchan-hoshino/fulcrum/releases/download/";

/// Build an Ed25519-signed GitHub Releases `ReleaseManifest`.
/// When `transition_legacy_url == true` (default for the rename transition release), uses the
/// GitHub-301-redirected `rinchan-hoshino/fulcrum/releases/download/` prefix so BOTH existing
/// v0.4.x (`fulcrum.exe`) and v0.5+ (`dbt.exe`) clients pass allowlist + signature verification.
#[allow(clippy::too_many_arguments)]
fn build_github_manifest(
    version: &str,
    published_at: &str,
    exe_sha256: &str,
    exe_size: u64,
    zip_sha256: &str,
    notes: &str,
    transition_legacy_url: bool,
    signing_key: &SigningKey,
) -> ReleaseManifest {
    let base = if transition_legacy_url {
        GITHUB_LEGACY_RELEASE_BASE
    } else {
        GITHUB_NEW_RELEASE_BASE
    };
    let zip_name = format!("DBT-v{version}-win64-portable.zip");
    let exe_url = format!("{base}v{version}/dbt.exe");
    let zip_url = format!("{base}v{version}/{zip_name}");
    build_signed_manifest(
        version,
        published_at,
        &exe_url,
        exe_sha256,
        exe_size,
        &zip_url,
        zip_sha256,
        notes,
        signing_key,
    )
}

/// Sign `dist/latest.json` for GitHub Releases (`xtask sign-github-manifest`).
/// Defaults to `--transition-legacy-url` (verifying cleanly on BOTH v0.4.1 and v0.5+);
/// pass `--new-url-only` after the transition window to switch URLs to `dota2-build-tracker`.
pub fn cmd_sign_github_manifest(
    root: &Path,
    args: &[String],
    package_fn: fn(&[String]) -> Result<(), String>,
) -> Result<(), String> {
    let mut notes = String::new();
    let mut exe_path = root
        .join("target")
        .join("x86_64-pc-windows-msvc")
        .join("release")
        .join("dbt.exe");
    let mut out_dir = root.join("dist");
    let mut transition_legacy_url = true;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--notes" => {
                if let Some(n) = args.get(i + 1) {
                    notes = n.clone();
                    i += 2;
                    continue;
                }
            }
            "--exe" => {
                if let Some(p) = args.get(i + 1) {
                    exe_path = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--out" => {
                if let Some(p) = args.get(i + 1) {
                    out_dir = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--new-url-only" => {
                transition_legacy_url = false;
                i += 1;
                continue;
            }
            "--transition-legacy-url" => {
                transition_legacy_url = true;
                i += 1;
                continue;
            }
            _ => {}
        }
        i += 1;
    }

    if notes.trim().is_empty() {
        return Err("Missing required --notes \"<player-readable release notes>\"".into());
    }
    validate_release_notes(&notes)?;

    if !exe_path.is_file() {
        return Err(format!(
            "Release binary not found at {}",
            exe_path.display()
        ));
    }

    // Mandatory pre-signing GitHub PE hard gate (PE64 + DXBC >= 14 + zero COS leak)
    let pe_report = verify_windows_release_pe(&exe_path, ReleaseChannel::GitHub)?;
    println!(
        "GitHub PE gate passed: exe={}, dxbc={} (vs={}, ps={}), manifests={:?}",
        exe_path.display(),
        pe_report.dxbc_total,
        pe_report.dxbc_vertex,
        pe_report.dxbc_pixel,
        pe_report.latest_json_urls
    );

    let pkg_args = vec![
        "--exe".to_string(),
        exe_path.to_string_lossy().to_string(),
        "--out".to_string(),
        out_dir.to_string_lossy().to_string(),
        "--channel".to_string(),
        "github".to_string(),
    ];
    package_fn(&pkg_args)?;

    let version = CURRENT_VERSION;
    let zip_name = format!("DBT-v{version}-win64-portable.zip");
    let zip_path = out_dir.join(&zip_name);
    let exe_bytes = fs::read(&exe_path).map_err(|e| e.to_string())?;
    let zip_bytes = fs::read(&zip_path).map_err(|e| e.to_string())?;
    if exe_bytes.len() < 2 || &exe_bytes[..2] != b"MZ" {
        return Err("Refusing to sign non-PE dbt.exe (missing MZ header)".into());
    }
    let exe_sha256 = sha256_hex(&exe_bytes);
    let zip_sha256 = sha256_hex(&zip_bytes);
    let exe_size = exe_bytes.len() as u64;

    let key_path = ed25519_key_path();
    let signing_key = load_verified_signing_key(&key_path)?;

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let manifest = build_github_manifest(
        version,
        &format_utc_rfc3339(now_secs),
        &exe_sha256,
        exe_size,
        &zip_sha256,
        &notes,
        transition_legacy_url,
        &signing_key,
    );

    // Self-verify on v0.5+ allowlist AND (when transitioning) strict v0.4.1 legacy prefix
    verify_manifest(&manifest, "0.0.1", &RELEASE_PUBKEY)
        .map_err(|e| format!("GitHub manifest v0.5+ self-verify failed: {e:?}"))?;
    if transition_legacy_url {
        verify_manifest_with_allowed_prefixes(
            &manifest,
            "0.0.1",
            &RELEASE_PUBKEY,
            &[GITHUB_LEGACY_RELEASE_BASE],
        )
        .map_err(|e| format!("GitHub manifest v0.4.1 self-verify failed: {e:?}"))?;
    }

    let out_path = out_dir.join("latest.json");
    let json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(&out_path, &json).map_err(|e| e.to_string())?;
    println!(
        "Signed GitHub Releases manifest -> {} (v{version}, transition_legacy_url={transition_legacy_url}, exe_url={})",
        out_path.display(),
        manifest.exe_url
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbt::core::updater::VerifyError;

    #[test]
    fn v05_rename_cos_dual_bridge_and_github_transition_verify_both_v041_and_v050() {
        let sk = SigningKey::from_bytes(&[0x55u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        let exe_sha = sha256_hex(b"MZ-dummy-dbt-exe");
        let zip_sha = sha256_hex(b"PK-dummy-dbt-zip");
        let exe_size = 2 * 1024 * 1024;
        let notes = "更名为 Dota 2 Build Tracker 并支持五维收藏";

        // 1. COS dual-publish: new `dbt/` manifest for v0.5+, legacy `fulcrum/` bridge for v0.4.1
        let cos_new_base = "https://cdn.example.com/dbt/";
        let cos_old_base = "https://cdn.example.com/fulcrum/";
        let m_cos_new = build_signed_manifest(
            "0.5.0",
            "2026-12-30T12:00:00Z",
            &format!("{cos_new_base}releases/v0.5.0/dbt.exe"),
            &exe_sha,
            exe_size,
            &format!("{cos_new_base}releases/v0.5.0/DBT-v0.5.0-win64-portable.zip"),
            &zip_sha,
            notes,
            &sk,
        );
        let m_cos_bridge = build_signed_manifest(
            "0.5.0",
            "2026-12-30T12:00:00Z",
            &format!("{cos_old_base}releases/v0.5.0/dbt.exe"),
            &exe_sha,
            exe_size,
            &format!("{cos_old_base}releases/v0.5.0/DBT-v0.5.0-win64-portable.zip"),
            &zip_sha,
            notes,
            &sk,
        );

        // Strict v0.4.1 COS client rejects `dbt/` prefix, accepts `fulcrum/` bridge cleanly!
        assert!(matches!(
            verify_manifest_with_allowed_prefixes(&m_cos_new, "0.4.1", &pk, &[cos_old_base]),
            Err(VerifyError::UrlNotAllowed(_))
        ));
        assert_eq!(
            verify_manifest_with_allowed_prefixes(&m_cos_bridge, "0.4.1", &pk, &[cos_old_base]),
            Ok(ManifestCheckOutcome::UpdateAvailable)
        );
        // New v0.5.0 COS client accepts `dbt/` manifest cleanly!
        assert_eq!(
            verify_manifest_with_allowed_prefixes(&m_cos_new, "0.4.1", &pk, &[cos_new_base]),
            Ok(ManifestCheckOutcome::UpdateAvailable)
        );

        // 2. GitHub Releases transition manifest passes BOTH v0.4.1 (strict legacy) AND v0.5.0 (dual allowlist)
        let m_gh_transition = build_github_manifest(
            "0.5.0",
            "2026-12-30T12:00:00Z",
            &exe_sha,
            exe_size,
            &zip_sha,
            notes,
            true,
            &sk,
        );
        assert_eq!(
            verify_manifest_with_allowed_prefixes(
                &m_gh_transition,
                "0.4.1",
                &pk,
                &[GITHUB_LEGACY_RELEASE_BASE]
            ),
            Ok(ManifestCheckOutcome::UpdateAvailable)
        );
        assert_eq!(
            verify_manifest(&m_gh_transition, "0.4.1", &pk),
            Ok(ManifestCheckOutcome::UpdateAvailable)
        );

        // Post-transition (`--new-url-only`) manifest passes v0.5.0 and uses `dota2-build-tracker`
        let m_gh_new = build_github_manifest(
            "0.5.1",
            "2026-12-31T12:00:00Z",
            &exe_sha,
            exe_size,
            &zip_sha,
            notes,
            false,
            &sk,
        );
        assert!(m_gh_new.exe_url.starts_with(GITHUB_NEW_RELEASE_BASE));
        assert_eq!(
            verify_manifest(&m_gh_new, "0.5.0", &pk),
            Ok(ManifestCheckOutcome::UpdateAvailable)
        );
    }

    #[test]
    fn load_verified_signing_key_rejects_missing_file_without_creating_it() {
        let missing = std::env::temp_dir().join(format!(
            "dbt_missing_key_{}_{}.json",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = fs::remove_file(&missing);
        let err = load_verified_signing_key(&missing).expect_err("missing key must fail");
        assert!(
            err.contains("DBT_SIGNING_KEY"),
            "error should prompt setting DBT_SIGNING_KEY, got: {err}"
        );
        assert!(
            !missing.exists(),
            "release key loader must never auto-generate a key file at {}",
            missing.display()
        );
    }

    #[test]
    fn load_verified_signing_key_rejects_mismatched_pubkey() {
        let tmp_path = std::env::temp_dir().join(format!(
            "dbt_mismatch_key_{}_{}.json",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let key_file = ensure_ed25519_keypair(&tmp_path).expect("test keygen should succeed");
        assert_ne!(
            hex_decode(&key_file.pubkey_hex).unwrap().as_slice(),
            RELEASE_PUBKEY.as_slice()
        );
        let err = load_verified_signing_key(&tmp_path)
            .expect_err("mismatched signing key must fail fast");
        let _ = fs::remove_file(&tmp_path);
        assert!(
            err.contains("mismatch") && err.contains(&hex_encode(&RELEASE_PUBKEY)),
            "error should report public key mismatch, got: {err}"
        );
    }
}
