//! Pure-Rust Ed25519 keygen & Tencent Cloud COS XML API V5 publisher (`xtask publish-cos`).
//! Never prints secret keys, seed hex, or authorization headers to stdout/stderr.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ed25519_dalek::{Signer, SigningKey};
use fulcrum::core::updater::{
    canonical_signing_payload, hex_decode, hex_encode, sha256_hex, validate_release_notes,
    verify_manifest, ManifestCheckOutcome, ReleaseManifest, CURRENT_VERSION, RELEASE_PUBKEY,
    UPDATE_BASE_URL,
};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::{Digest as Sha1Digest, Sha1};

type HmacSha1 = Hmac<Sha1>;

fn cos_env_path() -> PathBuf {
    std::env::var("FULCRUM_COS_ENV")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".secrets/cos.env"))
}

fn ed25519_key_path() -> PathBuf {
    std::env::var("FULCRUM_SIGNING_KEY")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".secrets/fulcrum-ed25519.json"))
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
                "Failed to read COS credentials file {} (set FULCRUM_COS_ENV): {e}",
                path.display()
            )
        })?;
        let mut secret_id = None;
        let mut secret_key = None;
        let mut host = None;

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
                    _ => {}
                }
            }
        }

        let cfg = Self {
            secret_id: secret_id.ok_or("Missing SecretId in COS env")?,
            secret_key: secret_key.ok_or("Missing SecretKey in COS env")?,
            host: host.ok_or("Missing Host in COS env")?,
        };
        let expected_prefix = format!("https://{}/fulcrum/", cfg.host);
        if expected_prefix != UPDATE_BASE_URL {
            return Err(format!(
                "COS host mismatch: expected {UPDATE_BASE_URL}, got {expected_prefix}"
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

fn ensure_ed25519_keypair(path: &Path) -> Result<Ed25519KeyFile, String> {
    if path.is_file() {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let parsed: Ed25519KeyFile = serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid key JSON at {}: {e}", path.display()))?;
        return Ok(parsed);
    }

    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|e| format!("getrandom failed: {e}"))?;
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key();

    let key_file = Ed25519KeyFile {
        purpose: "Fulcrum (Dota 2 HUD) official RFC 8032 Ed25519 release signing keypair".into(),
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

/// Publish `fulcrum.exe`, portable ZIP, and signed `latest.json` to personal Tencent Cloud COS,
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
        .join("fulcrum.exe");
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
            "Release binary not found at {} (run `cargo xwin build --release --target x86_64-pc-windows-msvc` first)",
            exe_path.display()
        ));
    }

    // Step 1: Ensure portable ZIP is freshly packaged
    let pkg_args = vec![
        "--exe".to_string(),
        exe_path.to_string_lossy().to_string(),
        "--out".to_string(),
        out_dir.to_string_lossy().to_string(),
    ];
    package_fn(&pkg_args)?;

    let version = CURRENT_VERSION;
    let zip_name = format!("Fulcrum-v{version}-win64-portable.zip");
    let zip_path = out_dir.join(&zip_name);
    if !zip_path.is_file() {
        return Err(format!("Expected portable ZIP missing at {}", zip_path.display()));
    }

    // Step 2: Load COS config and Ed25519 signing key
    let cos_env = cos_env_path();
    let key_path = ed25519_key_path();
    let cos_cfg = CosConfig::load(&cos_env)?;
    let key_file = ensure_ed25519_keypair(&key_path)?;
    let seed_vec = hex_decode(&key_file.seed_hex)?;
    let seed_arr: [u8; 32] = seed_vec
        .try_into()
        .map_err(|_| "Invalid 32-byte Ed25519 seed_hex")?;
    let signing_key = SigningKey::from_bytes(&seed_arr);
    let derived_pub = signing_key.verifying_key().to_bytes();

    if derived_pub != RELEASE_PUBKEY {
        return Err(format!(
            "Embedded RELEASE_PUBKEY in src/core/updater.rs does not match {}! Update RELEASE_PUBKEY to match pubkey_hex={}",
            key_path.display(),
            key_file.pubkey_hex
        ));
    }

    // Step 3: Read artifacts & compute SHA-256
    let exe_bytes = fs::read(&exe_path).map_err(|e| e.to_string())?;
    let zip_bytes = fs::read(&zip_path).map_err(|e| e.to_string())?;
    if exe_bytes.len() < 2 || &exe_bytes[..2] != b"MZ" {
        return Err("Refusing to publish non-PE fulcrum.exe (missing MZ header)".into());
    }
    let exe_sha256 = sha256_hex(&exe_bytes);
    let zip_sha256 = sha256_hex(&zip_bytes);
    let exe_size = exe_bytes.len() as u64;

    let exe_key = format!("fulcrum/releases/v{version}/fulcrum.exe");
    let zip_key = format!("fulcrum/releases/v{version}/{zip_name}");
    let models_key = "fulcrum/midway-models-v1.zip";
    let manifest_key = "fulcrum/latest.json";

    let exe_url = format!("{UPDATE_BASE_URL}releases/v{version}/fulcrum.exe");
    let zip_url = format!("{UPDATE_BASE_URL}releases/v{version}/{zip_name}");
    let models_url = fulcrum::core::midway::models_sync::MIDWAY_MODELS_URL;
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
    if !models_sha256.eq_ignore_ascii_case(fulcrum::core::midway::models_sync::MIDWAY_MODELS_SHA256)
    {
        return Err(format!(
            "dist/midway-models-v1.zip SHA-256 mismatch: local={} vs baked MIDWAY_MODELS_SHA256={}",
            models_sha256,
            fulcrum::core::midway::models_sync::MIDWAY_MODELS_SHA256
        ));
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let mut manifest = ReleaseManifest {
        version: version.to_string(),
        published_at: format_utc_rfc3339(now_secs),
        exe_url: exe_url.clone(),
        exe_sha256: exe_sha256.clone(),
        exe_size,
        zip_url: zip_url.clone(),
        zip_sha256: zip_sha256.clone(),
        notes,
        signature: String::new(),
    };
    let payload = canonical_signing_payload(&manifest);
    let sig = signing_key.sign(payload.as_bytes());
    manifest.signature = hex_encode(&sig.to_bytes());

    // Self-verify signed manifest against embedded RELEASE_PUBKEY before uploading
    let local_check = verify_manifest(&manifest, "0.0.1", &RELEASE_PUBKEY)
        .map_err(|e| format!("Local manifest self-verification failed: {e:?}"))?;
    assert_eq!(local_check, ManifestCheckOutcome::UpdateAvailable);

    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;

    // Step 4: Upload exe, zip, and latest.json to COS
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(120))
        .user_agent(&format!("Fulcrum-Publisher/{version}"))
        .build();

    println!(
        "Uploading fulcrum.exe ({:.2} MB) -> {exe_url}",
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
        models_key,
        "application/zip",
        Some("public, max-age=31536000, immutable"),
        &models_bytes,
    )?;

    println!("Uploading signed latest.json -> {manifest_url}");
    cos_put_object(
        &agent,
        &cos_cfg,
        manifest_key,
        "application/json; charset=utf-8",
        Some("no-cache, max-age=0"),
        &manifest_json,
    )?;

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
    println!("  [OK] {exe_url} (HTTP 200, {exe_size} bytes, SHA-256 verified)");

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

    Ok(())
}
