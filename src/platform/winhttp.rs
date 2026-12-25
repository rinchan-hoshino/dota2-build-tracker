use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_FLAG_SECURE,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

use crate::core::model::MetaMatrix;
use crate::core::rpg::catalog::{RpgCatalog, RPG_CATALOG_SCHEMA_VERSION};
use crate::core::rpg::copy_lint::lint_catalog;
use crate::platform::to_wide_null;

/// Public read-only personal GitHub raw endpoint for incremental RPG catalog refresh.
pub const DEFAULT_RPG_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/THE-cattail/fulcrum/main/assets/rpg_catalog.json";

pub struct HttpResponse {
    pub status: u32,
    pub body: Vec<u8>,
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub fn http_get(url: &str, timeout_ms: i32) -> Result<HttpResponse, String> {
    let (is_secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("Unsupported URL: {url}"));
    };

    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(443)),
        None => (authority.to_string(), if is_secure { 443 } else { 80 }),
    };

    let ua = to_wide_null("Fulcrum/0.1.0");
    let host_w = to_wide_null(&host);
    let method_w = to_wide_null("GET");
    let path_w = to_wide_null(&path_and_query);

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _session = WinHttpHandle(session);
        let _ = WinHttpSetTimeouts(session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), port, 0);
        if connect.is_null() {
            return Err(format!("WinHttpConnect failed for {host}"));
        }
        let _connect = WinHttpHandle(connect);

        let flags = if is_secure {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = WinHttpOpenRequest(
            connect,
            PCWSTR(method_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            return Err("WinHttpOpenRequest failed".into());
        }
        let _request = WinHttpHandle(request);

        let hdr = to_wide_null("Accept: application/json\r\n");
        let _ = WinHttpAddRequestHeaders(
            request,
            &hdr[..hdr.len() - 1],
            WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
        );

        WinHttpSendRequest(request, None, None, 0, 0, 0)
            .map_err(|e| format!("WinHttpSendRequest failed: {e}"))?;
        WinHttpReceiveResponse(request, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse failed: {e}"))?;

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("WinHttpQueryHeaders failed: {e}"))?;

        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(request, &mut avail)
                .map_err(|e| format!("WinHttpQueryDataAvailable failed: {e}"))?;
            if avail == 0 {
                break;
            }
            let start = out.len();
            out.resize(start + avail as usize, 0);
            let mut read: u32 = 0;
            WinHttpReadData(
                request,
                out[start..].as_mut_ptr() as *mut c_void,
                avail,
                &mut read,
            )
            .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
            out.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }

        Ok(HttpResponse { status, body: out })
    }
}

/// Silently refresh high-MMR base winrates & pick counts from OpenDota `/api/heroStats` (no API key).
pub fn refresh_hero_stats_incremental(base: &MetaMatrix) -> Result<MetaMatrix, String> {
    let resp = http_get("https://api.opendota.com/api/heroStats", 10_000)?;
    if resp.status != 200 {
        return Err(format!("OpenDota returned HTTP {}", resp.status));
    }
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&resp.body).map_err(|e| format!("Parse heroStats failed: {e}"))?;

    let mut updated = base.clone();
    let mut touched = 0usize;
    for row in &rows {
        let Some(id) = row.get("id").and_then(|v| v.as_u64()).map(|v| v as u16) else {
            continue;
        };
        let picks = row.get("8_pick").and_then(|v| v.as_u64()).unwrap_or(0)
            + row.get("7_pick").and_then(|v| v.as_u64()).unwrap_or(0);
        let wins = row.get("8_win").and_then(|v| v.as_u64()).unwrap_or(0)
            + row.get("7_win").and_then(|v| v.as_u64()).unwrap_or(0);
        if picks < 50 {
            continue;
        }
        let wr = ((wins as f64 + 25.0) / (picks as f64 + 50.0)) as f32;
        if let Some(h) = updated.heroes.iter_mut().find(|h| h.id == id) {
            h.winrate = (wr * 10000.0).round() / 10000.0;
            h.picks = picks as u32;
            touched += 1;
        }
    }
    if touched == 0 {
        return Err("No valid hero stats in response".into());
    }
    updated.updated_at = "live-refreshed".to_string();
    Ok(updated)
}

/// Silently fetch an updated public `rpg_catalog.json`, validating `schema_version` and `copy_lint`.
pub fn refresh_rpg_catalog_incremental(url: &str) -> Result<RpgCatalog, String> {
    let resp = http_get(url, 12_000)?;
    if resp.status != 200 {
        return Err(format!("RPG catalog fetch returned HTTP {}", resp.status));
    }
    let catalog: RpgCatalog = serde_json::from_slice(&resp.body)
        .map_err(|e| format!("Parse rpg_catalog.json failed: {e}"))?;
    if catalog.schema_version != RPG_CATALOG_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported rpg_catalog schema_version {}",
            catalog.schema_version
        ));
    }
    if catalog.heroes.is_empty() {
        return Err("Empty rpg_catalog heroes".into());
    }
    let violations = lint_catalog(&catalog);
    if !violations.is_empty() {
        return Err(format!(
            "Remote rpg_catalog failed copy_lint ({} violations)",
            violations.len()
        ));
    }
    Ok(catalog)
}
