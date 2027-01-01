//! Pure windowless `--self-test` verification for Windows release binaries.
//!
//! Safety contract (safe for Session 0 SSH while a fullscreen game is active):
//! - Zero HWND creation, zero MessageBoxW, zero console allocation, zero focus steal.
//! - Verifies embedded static databases, portrait/item/augment icon atlases,
//!   PE64 header, absence of empty-shader error sentinel, and loads every embedded
//!   DXBC shader blob into a real `ID3D11Device` (`HARDWARE`, falling back to `WARP`).

use std::collections::HashSet;

use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11PixelShader, ID3D11VertexShader,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};

use crate::core::atlas::PortraitAtlas;
use crate::core::engine::recommend_i18n;
use crate::core::i18n::Language;
use crate::core::midway::data::MidwayDb;
use crate::core::model::{DraftState, HeroDb};
use crate::core::pe_dxbc::{
    contains_missing_shader_sentinel, extract_valid_dxbc_blobs, validate_pe64_header,
    DxbcShaderStage, MIN_EMBEDDED_DXBC_SHADERS,
};
use crate::platform::{
    EMBEDDED_BRAND_ICON, EMBEDDED_META_JSON, EMBEDDED_MIDWAY_AUG_ICONS, EMBEDDED_MIDWAY_DATA,
    EMBEDDED_MIDWAY_ITEMS, EMBEDDED_PORTRAIT_ATLAS,
};

fn create_headless_d3d11_device() -> Result<(ID3D11Device, &'static str, D3D_FEATURE_LEVEL), String>
{
    let feature_levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let mut device: Option<ID3D11Device> = None;
    let mut actual_level = D3D_FEATURE_LEVEL_11_0;

    let hw_hr = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut actual_level),
            None,
        )
    };
    if hw_hr.is_ok() {
        if let Some(dev) = device {
            return Ok((dev, "hardware", actual_level));
        }
    }

    device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut actual_level),
            None,
        )
        .map_err(|e| format!("D3D11CreateDevice failed (hardware and WARP fallback): {e}"))?;
    }
    let dev = device.ok_or("D3D11CreateDevice returned null ID3D11Device")?;
    Ok((dev, "warp", actual_level))
}

/// Run the full headless Windows self-test and return a single-line diagnostic summary.
pub fn run_windows_self_test() -> Result<String, String> {
    // 1. Core static databases & recommendation engine smoke check
    let hero_db = HeroDb::load_with_embedded_baseline(None, EMBEDDED_META_JSON)
        .map_err(|e| format!("embedded meta_matrix.json parse failed: {e}"))?;
    if hero_db.matrix.heroes.len() < 120 {
        return Err(format!(
            "unexpectedly few heroes in embedded meta_matrix.json: {}",
            hero_db.matrix.heroes.len()
        ));
    }
    let empty_comfort = HashSet::new();
    let report = recommend_i18n(
        &hero_db,
        &DraftState::default(),
        &empty_comfort,
        5,
        Language::EnUs,
    );
    if report.recommendations.is_empty() {
        return Err("draft recommendation engine returned empty recommendations".into());
    }

    let midway_db = MidwayDb::from_json(EMBEDDED_MIDWAY_DATA)
        .map_err(|e| format!("embedded midway_data.json parse failed: {e}"))?;
    if midway_db.raw.heroes.len() < 30 || midway_db.raw.items.len() < 100 {
        return Err(format!(
            "embedded midway_data.json incomplete: heroes={}, items={}",
            midway_db.raw.heroes.len(),
            midway_db.raw.items.len()
        ));
    }

    // 2. Embedded icon atlases & brand PNG integrity
    let portraits = PortraitAtlas::parse(EMBEDDED_PORTRAIT_ATLAS)
        .map_err(|e| format!("hero_portraits.bin parse failed: {e}"))?;
    let midway_items = PortraitAtlas::parse(EMBEDDED_MIDWAY_ITEMS)
        .map_err(|e| format!("midway_items.bin parse failed: {e}"))?;
    let midway_augs = PortraitAtlas::parse(EMBEDDED_MIDWAY_AUG_ICONS)
        .map_err(|e| format!("midway_aug_icons.bin parse failed: {e}"))?;
    if portraits.len() < 120 || midway_items.len() < 100 || midway_augs.len() < 100 {
        return Err(format!(
            "embedded icon atlases incomplete: portraits={}, items={}, augs={}",
            portraits.len(),
            midway_items.len(),
            midway_augs.len()
        ));
    }
    if !EMBEDDED_BRAND_ICON.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("embedded icon.png missing valid PNG signature".into());
    }

    // 3. Inspect current_exe() PE64 image for embedded DXBC shaders and zero empty-shader sentinel
    let exe_path =
        std::env::current_exe().map_err(|e| format!("std::env::current_exe failed: {e}"))?;
    let exe_bytes = std::fs::read(&exe_path)
        .map_err(|e| format!("failed to read {}: {e}", exe_path.display()))?;
    validate_pe64_header(&exe_bytes)?;
    if contains_missing_shader_sentinel(&exe_bytes) {
        return Err(
            "binary contains gpui_renderer_d3d11 uncompiled-shader sentinel (0-byte .cso build)"
                .into(),
        );
    }
    let dxbc_blobs = extract_valid_dxbc_blobs(&exe_bytes);
    if dxbc_blobs.len() < MIN_EMBEDDED_DXBC_SHADERS {
        return Err(format!(
            "insufficient embedded DXBC shader blobs: found {} (need >= {})",
            dxbc_blobs.len(),
            MIN_EMBEDDED_DXBC_SHADERS
        ));
    }

    // 4. Create real windowless ID3D11Device and load every embedded DXBC shader blob
    let (device, driver_kind, feature_level) = create_headless_d3d11_device()?;
    let mut vs_ok = 0usize;
    let mut ps_ok = 0usize;

    for (idx, blob) in dxbc_blobs.iter().enumerate() {
        match blob.stage {
            DxbcShaderStage::Vertex => {
                let mut shader: Option<ID3D11VertexShader> = None;
                unsafe {
                    device
                        .CreateVertexShader(blob.bytes, None, Some(&mut shader))
                        .map_err(|e| {
                            format!(
                                "CreateVertexShader failed for DXBC #{idx} (offset=0x{:x}, {} bytes): {e}",
                                blob.offset,
                                blob.bytes.len()
                            )
                        })?;
                }
                if shader.is_none() {
                    return Err(format!("CreateVertexShader returned null for DXBC #{idx}"));
                }
                vs_ok += 1;
            }
            DxbcShaderStage::Pixel => {
                let mut shader: Option<ID3D11PixelShader> = None;
                unsafe {
                    device
                        .CreatePixelShader(blob.bytes, None, Some(&mut shader))
                        .map_err(|e| {
                            format!(
                                "CreatePixelShader failed for DXBC #{idx} (offset=0x{:x}, {} bytes): {e}",
                                blob.offset,
                                blob.bytes.len()
                            )
                        })?;
                }
                if shader.is_none() {
                    return Err(format!("CreatePixelShader returned null for DXBC #{idx}"));
                }
                ps_ok += 1;
            }
            DxbcShaderStage::Other(prog_type) => {
                return Err(format!(
                    "unexpected DXBC shader program type 0x{prog_type:04x} at DXBC #{idx}"
                ));
            }
        }
    }

    if vs_ok < 7 || ps_ok < 7 || vs_ok + ps_ok < MIN_EMBEDDED_DXBC_SHADERS {
        return Err(format!(
            "verified D3D11 shader counts below minimum: vs={vs_ok}, ps={ps_ok}, total={} (need vs>=7, ps>=7, total>={})",
            vs_ok + ps_ok,
            MIN_EMBEDDED_DXBC_SHADERS
        ));
    }

    Ok(format!(
        "self_test_detail driver={driver_kind} feature_level=0x{:x} heroes={} midway_heroes={} midway_items={} atlases={}/{}/{} d3d11_shaders=vs:{vs_ok}+ps:{ps_ok}(total:{})",
        feature_level.0,
        hero_db.matrix.heroes.len(),
        midway_db.raw.heroes.len(),
        midway_db.raw.items.len(),
        portraits.len(),
        midway_items.len(),
        midway_augs.len(),
        vs_ok + ps_ok
    ))
}
