use crate::core::midway::data::MidwayDb;
use crate::core::midway::models_sync::{
    validate_models_url, verify_and_extract_models_zip, ModelSyncStatus, MAX_MODELS_ZIP_SIZE,
    MIDWAY_MODELS_SHA256, MIDWAY_MODELS_URL, MIN_MODELS_ZIP_SIZE,
};
use crate::core::midway::mom_engine::{MidwayCaptureCtx, MomFrameAnalysis, MomVisionEngine};
use crate::core::midway::mom_place::{sign, PixelRect, Place, Shot};
use crate::core::midway::ocr_nn::default_local_models_dir;
use crate::core::vision::{
    copy_padded_bgra_rows, scan_draft_header, slice_bgra_client_rgb24, top_bar_ban_rects,
    HeroTemplate,
};
use crate::platform::to_wide_null;
use crate::platform::winhttp;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{IInspectable, Interface, PCWSTR};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
    GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetForegroundWindow, GetWindowRect, IsIconic, PostMessageW,
    WM_APP,
};

pub const WM_APP_VISION_UPDATE: u32 = WM_APP + 111;
pub const WM_APP_MIDWAY_VISION: u32 = WM_APP + 114;

#[derive(Debug, Clone)]
pub struct VisionUpdate {
    pub dota_window_found: bool,
    pub picks: [Option<u16>; 10], // 0..5 Radiant, 5..10 Dire
    pub bans: Vec<u16>,
}

#[derive(Debug, Clone)]
pub struct MidwayVisionUpdate {
    pub dota_window_found: bool,
    pub dota_foreground: bool,
    pub dota_client_rect: Option<(i32, i32, u32, u32)>,
    pub mom_analysis: Option<MomFrameAnalysis>,
    /// True when the 40Hz lightweight sign shutter detected shop exit (`<=33ms`, skipping OCR).
    pub shop_closed_fast: bool,
    /// True when the 60Hz lightweight modal shutter detected visitor or 3×3 modal exit (`<=66ms`).
    pub modal_closed_fast: bool,
    /// Optional `<0.3ms` bottom-HUD gold `+` button anchor update (zero OCR delay on level-up).
    pub fast_hud_plus: Option<Vec<crate::core::midway::shop::NormRect>>,
    pub model_sync_status: Option<ModelSyncStatus>,
    pub teammates: Option<Vec<String>>,
    pub teammate_auras: Option<Vec<String>>,
}

struct WgcDevice {
    d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
}

impl WgcDevice {
    fn create() -> Option<Self> {
        unsafe {
            let mut d3d_device: Option<ID3D11Device> = None;
            let mut d3d_context: Option<ID3D11DeviceContext> = None;
            let mut hr = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_context),
            );
            if hr.is_err() {
                hr = D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_device),
                    None,
                    Some(&mut d3d_context),
                );
            }
            if hr.is_err() {
                return None;
            }
            let d3d_device = d3d_device?;
            let d3d_context = d3d_context?;
            let dxgi_device: IDXGIDevice = d3d_device.cast().ok()?;
            let inspectable = CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device).ok()?;
            let winrt_device: IDirect3DDevice = inspectable.cast().ok()?;
            Some(Self {
                d3d_device,
                d3d_context,
                winrt_device,
            })
        }
    }
}

struct WgcSession {
    hwnd: HWND,
    item: GraphicsCaptureItem,
    closed_token: Option<EventRegistrationToken>,
    item_closed: Arc<AtomicBool>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    pool_size: SizeInt32,
    staging: Option<ID3D11Texture2D>,
    staging_size: (u32, u32),
    has_frame: bool,
}

impl Drop for WgcSession {
    fn drop(&mut self) {
        if let Some(tok) = self.closed_token {
            let _ = self.item.RemoveClosed(tok);
        }
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Single-path `Windows.Graphics.Capture` (WGC) window-scoped capture surface.
/// Captures `dota_hwnd` directly via DWM/Direct3D11 (`IGraphicsCaptureItemInterop::CreateForWindow`)
/// so DBT windows remain normally capturable by screen recorders without occluding vision.
/// Auto-closes its capture session immediately via `stop()` whenever idle/unfocused/minimized.
#[derive(Default)]
pub struct WindowCaptureSurface {
    device: Option<WgcDevice>,
    session: Option<WgcSession>,
    win_w: u32,
    win_h: u32,
    client_dx: i32,
    client_dy: i32,
    frame_seq: u64,
    bgra: Vec<u8>,
}

impl Drop for WindowCaptureSurface {
    fn drop(&mut self) {
        self.stop();
    }
}

impl WindowCaptureSurface {
    /// Immediately close and release any active WGC session & frame pool (0 GPU/CPU overhead when idle).
    pub fn stop(&mut self) {
        self.session = None;
        self.win_w = 0;
        self.win_h = 0;
        self.client_dx = 0;
        self.client_dy = 0;
        self.bgra.clear();
    }

    fn ensure_device(&mut self) -> Option<&WgcDevice> {
        if self.device.is_none() {
            self.device = WgcDevice::create();
        }
        self.device.as_ref()
    }

    fn start_session(&mut self, hwnd: HWND) -> bool {
        self.stop();
        let Some(winrt_device) = self.ensure_device().map(|d| d.winrt_device.clone()) else {
            return false;
        };
        unsafe {
            let Ok(interop) =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            else {
                return false;
            };
            let Ok(item): windows::core::Result<GraphicsCaptureItem> =
                interop.CreateForWindow(hwnd)
            else {
                return false;
            };
            let Ok(item_size) = item.Size() else {
                return false;
            };
            if item_size.Width <= 0 || item_size.Height <= 0 {
                return false;
            }
            let item_closed = Arc::new(AtomicBool::new(false));
            let closed_flag = item_closed.clone();
            let closed_token = item
                .Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(
                    move |_, _| {
                        closed_flag.store(true, Ordering::Relaxed);
                        Ok(())
                    },
                ))
                .ok();
            let Ok(pool) = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                item_size,
            ) else {
                if let Some(tok) = closed_token {
                    let _ = item.RemoveClosed(tok);
                }
                return false;
            };
            let Ok(session) = pool.CreateCaptureSession(&item) else {
                if let Some(tok) = closed_token {
                    let _ = item.RemoveClosed(tok);
                }
                let _ = pool.Close();
                return false;
            };
            // Disable cursor and yellow capture border when supported by the OS (ignore E_NOINTERFACE on older builds)
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);
            if session.StartCapture().is_err() {
                if let Some(tok) = closed_token {
                    let _ = item.RemoveClosed(tok);
                }
                let _ = session.Close();
                let _ = pool.Close();
                return false;
            }
            self.session = Some(WgcSession {
                hwnd,
                item,
                closed_token,
                item_closed,
                pool,
                session,
                pool_size: item_size,
                staging: None,
                staging_size: (0, 0),
                has_frame: false,
            });
            true
        }
    }

    /// Compute `(client_dx, client_dy)` relative to the DWM extended frame bounds captured by WGC.
    /// In borderless fullscreen this is naturally `(0, 0)`; in windowed mode it skips the title bar/frame.
    unsafe fn update_client_offset(&mut self, hwnd: HWND, client_screen_origin: POINT) {
        let mut frame_rect = RECT::default();
        let got_dwm = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame_rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok();
        if !got_dwm && GetWindowRect(hwnd, &mut frame_rect).is_err() {
            self.client_dx = 0;
            self.client_dy = 0;
            return;
        }
        self.client_dx = (client_screen_origin.x - frame_rect.left).max(0);
        self.client_dy = (client_screen_origin.y - frame_rect.top).max(0);
    }

    /// Capture the latest WGC frame for `hwnd` into the reusable tightly packed BGRA buffer.
    /// Drains the frame pool to keep only the newest frame, reuses the cached frame when stationary,
    /// and strictly copies rows using `mapped.RowPitch`.
    pub fn capture_window(&mut self, hwnd: HWND, client_screen_origin: POINT) -> bool {
        let needs_restart = self
            .session
            .as_ref()
            .map(|s| s.hwnd != hwnd || s.item_closed.load(Ordering::Relaxed))
            .unwrap_or(true);
        let newly_started = needs_restart;
        if needs_restart && !self.start_session(hwnd) {
            return false;
        }

        // Drain the pool to obtain only the latest frame (briefly wait up to 250ms on fresh session)
        let mut latest_frame: Option<Direct3D11CaptureFrame> = None;
        let max_polls = if newly_started { 25 } else { 1 };
        for attempt in 0..max_polls {
            if let Some(sess) = self.session.as_ref() {
                while let Ok(frame) = sess.pool.TryGetNextFrame() {
                    if let Some(prev) = latest_frame.replace(frame) {
                        let _ = prev.Close();
                    }
                }
            }
            if latest_frame.is_some() || attempt + 1 >= max_polls {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        unsafe {
            self.update_client_offset(hwnd, client_screen_origin);
        }

        let Some(frame) = latest_frame else {
            // Static scene with no new WGC frame yet: reuse cached latest frame for same HWND
            return self.session.as_ref().is_some_and(|s| s.has_frame)
                && self.win_w > 0
                && self.win_h > 0;
        };

        let result = (|| -> bool {
            let Ok(content_size) = frame.ContentSize() else {
                return false;
            };
            if content_size.Width <= 0 || content_size.Height <= 0 {
                return false;
            }

            let Some(dev) = self.device.as_ref() else {
                return false;
            };
            let Some(sess) = self.session.as_mut() else {
                return false;
            };

            if content_size != sess.pool_size
                && sess
                    .pool
                    .Recreate(
                        &dev.winrt_device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        content_size,
                    )
                    .is_ok()
            {
                sess.pool_size = content_size;
                sess.staging = None;
                sess.staging_size = (0, 0);
            }

            let Ok(surface) = frame.Surface() else {
                return false;
            };
            let Ok(access): windows::core::Result<IDirect3DDxgiInterfaceAccess> = surface.cast()
            else {
                return false;
            };
            let Ok(tex): windows::core::Result<ID3D11Texture2D> =
                (unsafe { access.GetInterface() })
            else {
                return false;
            };

            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe {
                tex.GetDesc(&mut desc);
            }
            let tw = desc.Width;
            let th = desc.Height;
            if tw == 0 || th == 0 {
                return false;
            }

            if sess.staging.is_none() || sess.staging_size != (tw, th) {
                let staging_desc = D3D11_TEXTURE2D_DESC {
                    Width: tw,
                    Height: th,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: desc.Format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut created: Option<ID3D11Texture2D> = None;
                if unsafe {
                    dev.d3d_device
                        .CreateTexture2D(&staging_desc, None, Some(&mut created))
                }
                .is_err()
                {
                    return false;
                }
                sess.staging = created;
                sess.staging_size = (tw, th);
            }

            let Some(staging) = sess.staging.as_ref() else {
                return false;
            };

            let copy_w = (content_size.Width as u32).min(tw);
            let copy_h = (content_size.Height as u32).min(th);
            if copy_w == 0 || copy_h == 0 {
                return false;
            }

            unsafe {
                dev.d3d_context.CopyResource(staging, &tex);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                if dev
                    .d3d_context
                    .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .is_err()
                {
                    return false;
                }
                let ok = if !mapped.pData.is_null() && mapped.RowPitch >= copy_w * 4 {
                    let row_pitch = mapped.RowPitch as usize;
                    let src_len = (copy_h as usize - 1) * row_pitch + (copy_w as usize) * 4;
                    let src = std::slice::from_raw_parts(mapped.pData as *const u8, src_len);
                    copy_padded_bgra_rows(src, row_pitch, copy_w, copy_h, &mut self.bgra)
                } else {
                    false
                };
                dev.d3d_context.Unmap(staging, 0);
                if ok {
                    self.win_w = copy_w;
                    self.win_h = copy_h;
                    self.frame_seq = self.frame_seq.wrapping_add(1);
                    sess.has_frame = true;
                }
                ok
            }
        })();

        let _ = frame.Close();
        result
    }

    /// Slice a client-area ROI `(cx, cy, w, h)` from the last captured frame into tightly packed RGB24.
    pub fn slice_client_rgb24(&self, cx: i32, cy: i32, w: u32, h: u32) -> Option<Vec<u8>> {
        slice_bgra_client_rgb24(
            &self.bgra,
            self.win_w,
            self.win_h,
            self.client_dx,
            self.client_dy,
            cx,
            cy,
            w,
            h,
        )
    }

    /// Crop a small client-area rectangle directly from the latest BGRA frame (zero full-frame copy).
    pub fn slice_client_bgra_rect(&self, r: PixelRect, cw: u32, ch: u32) -> Option<Shot> {
        if cw == 0 || ch == 0 || self.win_w == 0 || self.win_h == 0 {
            return None;
        }
        let x0 = r.left.clamp(0, cw as i32) as u32;
        let y0 = r.top.clamp(0, ch as i32) as u32;
        let x1 = r.right.clamp(x0 as i32, cw as i32) as u32;
        let y1 = r.bottom.clamp(y0 as i32, ch as i32) as u32;
        let rw = x1.saturating_sub(x0);
        let rh = y1.saturating_sub(y0);
        if rw == 0 || rh == 0 {
            return None;
        }
        let sx0 = (self.client_dx.max(0) as u32).saturating_add(x0);
        let sy0 = (self.client_dy.max(0) as u32).saturating_add(y0);
        if sx0 + rw > self.win_w || sy0 + rh > self.win_h {
            return None;
        }
        let row_bytes = (rw as usize) * 4;
        let stride = (self.win_w as usize) * 4;
        let mut out = vec![0u8; (rh as usize) * row_bytes];
        for y in 0..(rh as usize) {
            let src_off = (sy0 as usize + y) * stride + (sx0 as usize) * 4;
            let dst_off = y * row_bytes;
            out[dst_off..dst_off + row_bytes]
                .copy_from_slice(&self.bgra[src_off..src_off + row_bytes]);
        }
        Some(Shot::from_bgra(rw as i32, rh as i32, out))
    }

    /// Lightweight `<0.2ms` SHOP/商店 sign shutter check directly on the latest WGC buffer
    /// (crops only the two tiny vertical sign strips instead of copying the full 4K frame).
    /// Returns `Some((sign_open, min_sign_distance))`.
    pub fn detect_shop_sign_fast(&self, place: &Place, cw: u32, ch: u32) -> Option<(bool, f32)> {
        let n_shot = self.slice_client_bgra_rect(place.sign(false), cw, ch)?;
        let w_shot = self.slice_client_bgra_rect(place.sign(true), cw, ch)?;
        let n_sig = sign::sig(&n_shot);
        let w_sig = sign::sig(&w_shot);
        let d_min = sign::sign(&n_sig).min(sign::sign(&w_sig));
        Some((sign::is(&n_sig) || sign::is(&w_sig), d_min))
    }

    /// Lightweight `<0.3ms` liveness check for the 3×3 augment socket-picker modal directly on the
    /// latest WGC buffer (crops only the small header & body strips instead of copying the full frame).
    pub fn detect_socket_modal_alive_fast(&self, place: &Place, cw: u32, ch: u32) -> bool {
        let slice_roi = |nx0: f64, ny0: f64, nx1: f64, ny1: f64| -> Option<Shot> {
            let (fx0, fy0) = place.mid_norm_to_screen(nx0, ny0);
            let (fx1, fy1) = place.mid_norm_to_screen(nx1, ny1);
            let rx0 = (fx0 * cw as f32).round() as i32;
            let ry0 = (fy0 * ch as f32).round() as i32;
            let rx1 = (fx1 * cw as f32).round() as i32;
            let ry1 = (fy1 * ch as f32).round() as i32;
            self.slice_client_bgra_rect(PixelRect::new(rx0, ry0, rx1, ry1), cw, ch)
        };
        let Some(hdr) = slice_roi(0.55, 0.625, 0.92, 0.665) else {
            return false;
        };
        let h_sx = (hdr.w / 48).max(1) as usize;
        let h_sy = (hdr.h / 10).max(1) as usize;
        let mut bright_title = 0u32;
        let mut h_total = 0u32;
        for yy in (0..hdr.h).step_by(h_sy) {
            for xx in (0..hdr.w).step_by(h_sx) {
                let (r, g, b) = hdr.px(xx, yy);
                if 0.299 * r + 0.587 * g + 0.114 * b > 140.0 {
                    bright_title += 1;
                }
                h_total += 1;
            }
        }
        if h_total == 0 || (bright_title as f32 / h_total as f32) < 0.010 {
            return false;
        }
        let Some(body) = slice_roi(0.49, 0.670, 0.94, 0.830) else {
            return false;
        };
        let b_sx = (body.w / 36).max(1) as usize;
        let b_sy = (body.h / 14).max(1) as usize;
        let mut dark_panel = 0u32;
        let mut b_total = 0u32;
        for yy in (0..body.h).step_by(b_sy) {
            for xx in (0..body.w).step_by(b_sx) {
                let (r, g, b) = body.px(xx, yy);
                // Count both the native 3×3 dark-slate body AND any dark Dota 2 hover tooltip
                // covering cells/gears so hovering an augment NEVER triggers a false modal-close!
                if r < 55.0 && g < 58.0 && b < 72.0 {
                    dark_panel += 1;
                }
                b_total += 1;
            }
        }
        b_total > 0 && (dark_panel as f32 / b_total as f32) >= 0.28
    }

    /// Lightweight `<0.3ms` liveness check for the central Visitor / Boss reward card modal directly
    /// on the latest WGC buffer (detects the signature dark-green wood card panels).
    pub fn detect_visitor_modal_alive_fast(&self, place: &Place, cw: u32, ch: u32) -> bool {
        let (fx0, fy0) = place.mid_norm_to_screen(0.39, 0.32);
        let (fx1, fy1) = place.mid_norm_to_screen(0.75, 0.64);
        let rx0 = (fx0 * cw as f32).round() as i32;
        let ry0 = (fy0 * ch as f32).round() as i32;
        let rx1 = (fx1 * cw as f32).round() as i32;
        let ry1 = (fy1 * ch as f32).round() as i32;
        let Some(sub) = self.slice_client_bgra_rect(PixelRect::new(rx0, ry0, rx1, ry1), cw, ch)
        else {
            return false;
        };
        let sx = (sub.w / 36).max(1) as usize;
        let sy = (sub.h / 24).max(1) as usize;
        let mut green_wood = 0u32;
        let mut total = 0u32;
        for yy in (0..sub.h).step_by(sy) {
            for xx in (0..sub.w).step_by(sx) {
                let (r, g, b) = sub.px(xx, yy);
                if g > r + 6.0 && g > b + 3.0 && g > 28.0 && g < 115.0 {
                    green_wood += 1;
                }
                total += 1;
            }
        }
        // Tolerate up to ~45% hover-tooltip / golden-glow occlusion over the 3-card region.
        total > 0 && (green_wood as f32 / total as f32) >= 0.14
    }

    /// Lightweight `<0.3ms` bottom-HUD gold `+` button scan directly on the latest WGC buffer
    /// (crops only the ~1.6% bottom skill-bar ROI instead of copying 4K or running PP-OCRv6).
    pub fn scan_hud_plus_buttons_fast(
        &self,
        place: &Place,
        cw: u32,
        ch: u32,
    ) -> Vec<crate::core::midway::shop::NormRect> {
        use crate::core::midway::pregame;
        use crate::core::midway::shop::NormRect;

        let roi = pregame::mid_norm_rect(place, 0.35, 0.815, 0.27, 0.060);
        let rx0 = (roi.x * cw as f32).round() as i32;
        let ry0 = (roi.y * ch as f32).round() as i32;
        let rx1 = ((roi.x + roi.w) * cw as f32).round() as i32;
        let ry1 = ((roi.y + roi.h) * ch as f32).round() as i32;
        let Some(sub) =
            self.slice_client_bgra_rect(PixelRect::new(rx0, ry0, rx1, ry1), cw, ch)
        else {
            return Vec::new();
        };
        let eff_w = place.full.min(place.w()).max(1.0);
        let min_w = (0.019 * eff_w).round().max(12.0) as i32;
        let max_w = (0.038 * eff_w).round().max(24.0) as i32;
        let min_h = (0.020 * ch as f64).round().max(8.0) as i32;
        let local = pregame::scan_hud_plus_buttons_in_roi(
            &sub, 0, 0, sub.w, sub.h, min_w, max_w, min_h,
        );
        local
            .into_iter()
            .map(|b| NormRect {
                x: roi.x + b.x * roi.w,
                y: roi.y + b.y * roi.h,
                w: b.w * roi.w,
                h: b.h * roi.h,
            })
            .collect()
    }

    /// Extract the Dota 2 client area `(0, 0, cw, ch)` as a tightly packed BGRA `Shot`
    /// for `MomVisionEngine` (PP-OCRv6 + mom-core).
    /// When the client area exceeds 1920px wide (e.g. 4K `3840×2160`), downsamples directly
    /// to `<= 1920px` wide during extraction (matching original `capture::grab(r, 1920)`),
    /// cutting per-frame memory copy by 75% (33MB -> 8MB) and eliminating redundant 4K scaling.
    pub fn slice_client_bgra_shot(&self, cw: u32, ch: u32) -> Option<Shot> {
        if cw == 0 || ch == 0 || self.win_w == 0 || self.win_h == 0 {
            return None;
        }
        let sx0 = self.client_dx.max(0) as u32;
        let sy0 = self.client_dy.max(0) as u32;
        if sx0 >= self.win_w || sy0 >= self.win_h {
            return None;
        }
        let copy_w = cw.min(self.win_w - sx0);
        let copy_h = ch.min(self.win_h - sy0);
        if copy_w < 320 || copy_h < 200 {
            return None;
        }
        let row_bytes = (copy_w as usize) * 4;
        let stride = (self.win_w as usize) * 4;
        if (sy0 as usize + copy_h as usize - 1) * stride + (sx0 as usize) * 4 + row_bytes
            > self.bgra.len()
        {
            return None;
        }
        if copy_w > 1920 {
            let dst_w = 1920usize;
            let dst_h = ((copy_h as u64 * dst_w as u64 + (copy_w as u64 / 2)) / copy_w as u64)
                .max(200) as usize;
            let mut out = vec![0u8; dst_w * dst_h * 4];
            let sx0_u = sx0 as usize;
            let sy0_u = sy0 as usize;
            let cw_u = copy_w as usize;
            let ch_u = copy_h as usize;
            for dy in 0..dst_h {
                let sy = sy0_u + (dy * ch_u) / dst_h;
                let src_row = sy * stride;
                let dst_row = dy * dst_w * 4;
                for dx in 0..dst_w {
                    let sx = sx0_u + (dx * cw_u) / dst_w;
                    let si = src_row + sx * 4;
                    let di = dst_row + dx * 4;
                    out[di..di + 4].copy_from_slice(&self.bgra[si..si + 4]);
                }
            }
            return Some(Shot::from_bgra(dst_w as i32, dst_h as i32, out));
        }
        let mut out = vec![0u8; (copy_h as usize) * row_bytes];
        for y in 0..(copy_h as usize) {
            let src_off = (sy0 as usize + y) * stride + (sx0 as usize) * 4;
            let dst_off = y * row_bytes;
            out[dst_off..dst_off + row_bytes]
                .copy_from_slice(&self.bgra[src_off..src_off + row_bytes]);
        }
        Some(Shot::from_bgra(copy_w as i32, copy_h as i32, out))
    }
}

/// Fast sparse FNV-1a hash of a BGRA `Shot` to skip redundant OCR when the frame is static.
/// Includes high-density local sampling bands over the shop reroll price strip and bottom-right
/// HUD gold box so reroll cost / gold digit changes never slip through the coarse 48×32 grid.
fn shot_sample_hash_bgra(shot: &Shot) -> u64 {
    if shot.w <= 0 || shot.h <= 0 || shot.bgra.is_empty() {
        return 0;
    }
    let w = shot.w as usize;
    let h = shot.h as usize;
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut mix_px = |x: usize, y: usize| {
        let off = (y * w + x) * 4;
        if off + 3 <= shot.bgra.len() {
            // Quantize top 5 bits per channel to ignore 1-bit DWM noise
            let b = (shot.bgra[off] >> 3) as u64;
            let g = (shot.bgra[off + 1] >> 3) as u64;
            let r = (shot.bgra[off + 2] >> 3) as u64;
            let v = (r << 10) | (g << 5) | b;
            hash ^= v;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };

    let step_x = (w / 48).max(1);
    let step_y = (h / 32).max(1);
    let mut y = step_y / 2;
    while y < h {
        let mut x = step_x / 2;
        while x < w {
            mix_px(x, y);
            x += step_x;
        }
        y += step_y;
    }

    // High-density local bands:
    // 1) Shop reroll button & shop gold strip (x: 0.05..0.55, y: 0.78..0.90)
    // 2) Bottom-right HUD gold box (x: 0.86..0.99, y: 0.91..0.99)
    // 3) Central visitor/boss reward card band (x: 0.24..0.76, y: 0.28..0.56)
    // 4) Bottom-right 3×3 socket-picker modal band (x: 0.46..0.96, y: 0.58..0.86)
    let dense_step = (h / 270).max(2);
    for (fx0, fx1, fy0, fy1) in [
        (0.05_f64, 0.55_f64, 0.78_f64, 0.90_f64),
        (0.86_f64, 0.99_f64, 0.91_f64, 0.99_f64),
        (0.24_f64, 0.76_f64, 0.28_f64, 0.56_f64),
        (0.46_f64, 0.96_f64, 0.58_f64, 0.86_f64),
    ] {
        let x0 = ((fx0 * w as f64) as usize).min(w.saturating_sub(1));
        let x1 = ((fx1 * w as f64) as usize).min(w);
        let y0 = ((fy0 * h as f64) as usize).min(h.saturating_sub(1));
        let y1 = ((fy1 * h as f64) as usize).min(h);
        let mut yy = y0;
        while yy < y1 {
            let mut xx = x0;
            while xx < x1 {
                mix_px(xx, yy);
                xx += dense_step;
            }
            yy += dense_step;
        }
    }

    hash
}

/// Spawn a single background download thread for `midway-models-v1.zip` (strict COS allowlist + SHA-256 + atomic extract).
fn spawn_models_sync_download() -> Receiver<Result<PathBuf, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = (|| -> Result<PathBuf, String> {
            validate_models_url(MIDWAY_MODELS_URL)?;
            let resp = winhttp::http_get(MIDWAY_MODELS_URL, 60_000)?;
            if resp.status != 200 {
                return Err(format!("models HTTP status {}", resp.status));
            }
            if resp.body.len() < MIN_MODELS_ZIP_SIZE || resp.body.len() > MAX_MODELS_ZIP_SIZE {
                return Err(format!(
                    "models zip size out of bounds: {} bytes",
                    resp.body.len()
                ));
            }
            // Prefer `<exe_dir>/models/`, falling back to `%LOCALAPPDATA%\DBT\models\` if unwritable
            let exe_models = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("models")));
            if let Some(ref dir) = exe_models {
                if let Ok(path) =
                    verify_and_extract_models_zip(&resp.body, MIDWAY_MODELS_SHA256, dir)
                {
                    return Ok(path);
                }
            }
            let local_dir = default_local_models_dir()
                .ok_or_else(|| "LOCALAPPDATA unavailable for models fallback".to_string())?;
            verify_and_extract_models_zip(&resp.body, MIDWAY_MODELS_SHA256, &local_dir)
        })();
        let _ = tx.send(res);
    });
    rx
}

/// Passive background scanner that locates a running Dota 2 window and scans its top draft header
/// (10 pick portrait slots + 10 ban strip slots) at ~2 Hz during Hero Selection (zero memory read).
pub fn spawn_vision_scanner(
    hwnd_raw: isize,
    templates: Arc<Vec<HeroTemplate>>,
    hero_selection_active: Arc<AtomicBool>,
    midway_active: Arc<AtomicBool>,
    bp_capture_suppressed: Arc<AtomicBool>,
    tx: Sender<VisionUpdate>,
) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let title_w = to_wide_null("Dota 2");
        let mut surface = WindowCaptureSurface::default();
        let mut last_found = false;
        let mut last_picks = [None; 10];
        let mut last_bans: Vec<u16> = Vec::new();
        loop {
            let in_hero_sel = hero_selection_active.load(Ordering::Relaxed);
            let interval_ms = if in_hero_sel {
                500 // ~2 Hz during active hero selection
            } else {
                1500
            };
            std::thread::sleep(Duration::from_millis(interval_ms));

            // Strict mutual exclusion with Mode 2 WGC session, and zero capture once GSI
            // confirms Dota 2 has left Hero Selection / Strategy Time (no-GSI stays active).
            if midway_active.load(Ordering::Relaxed)
                || bp_capture_suppressed.load(Ordering::Relaxed)
            {
                surface.stop();
                continue;
            }

            let dota_hwnd = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr())).ok() };
            let Some(dh) = dota_hwnd.filter(|h| !h.0.is_null()) else {
                surface.stop();
                if last_found {
                    last_found = false;
                    last_picks = [None; 10];
                    last_bans.clear();
                    let _ = tx.send(VisionUpdate {
                        dota_window_found: false,
                        picks: [None; 10],
                        bans: Vec::new(),
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_VISION_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                continue;
            };
            let iconic = unsafe { IsIconic(dh).as_bool() };
            let fg = unsafe { GetForegroundWindow() };
            let is_fg = !iconic && (fg == dh || fg == HWND(hwnd_raw as *mut _));
            if !is_fg {
                surface.stop();
                continue;
            }
            let mut cr = RECT::default();
            if unsafe { GetClientRect(dh, &mut cr) }.is_err() {
                surface.stop();
                continue;
            }
            let cw = (cr.right - cr.left).max(0) as u32;
            let ch = (cr.bottom - cr.top).max(0) as u32;
            if cw < 800 || ch < 450 {
                surface.stop();
                continue;
            }
            let mut origin = POINT { x: 0, y: 0 };
            unsafe {
                let _ = ClientToScreen(dh, &mut origin);
            }

            let mut detected_picks = [None; 10];
            let mut detected_bans = Vec::new();

            if !templates.is_empty() && surface.capture_window(dh, origin) {
                // Slice only the top draft header strip (y = 0..ban_bottom) from the latest WGC frame
                let ban_rects = top_bar_ban_rects(cw, ch);
                let header_h = (ban_rects[0].y + ban_rects[0].h + 4).min(ch);
                if let Some(header_rgb) = surface.slice_client_rgb24(0, 0, cw, header_h) {
                    let needed = (cw as usize) * (header_h as usize) * 3;
                    if header_rgb.len() == needed {
                        let scan = scan_draft_header(&header_rgb, cw, ch, &templates, 0.72);
                        detected_picks = scan.picks;
                        detected_bans = scan.bans;
                    }
                }
            }

            if !last_found || detected_picks != last_picks || detected_bans != last_bans {
                last_found = true;
                last_picks = detected_picks;
                last_bans = detected_bans.clone();
                let _ = tx.send(VisionUpdate {
                    dota_window_found: true,
                    picks: detected_picks,
                    bans: detected_bans,
                });
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_VISION_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    });
}

/// Mode 2 (Midway of Madness) vision scanner powered by `MomVisionEngine` (`rten 0.28` + `PP-OCRv6`).
/// - Strictly single-path WGC (`WindowCaptureSurface`), zero WinRT `Windows.Media.Ocr` fallback.
/// - Sleeps at 0 CPU when `AppMode != Midway` or Dota 2 is unfocused / minimized.
/// - Never downloads `midway-models-v1.zip` silently: reports `ModelSyncStatus::Missing` until the
///   user explicitly approves download via UI (`model_download_approved`), then downloads with
///   SHA-256 verification and hot-initializes `MomVisionEngine`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_midway_vision_scanner(
    hwnd_raw: isize,
    midway_db: Arc<MidwayDb>,
    midway_active: Arc<AtomicBool>,
    model_download_approved: Arc<AtomicBool>,
    shared_ctx: Arc<Mutex<MidwayCaptureCtx>>,
    tx: Sender<MidwayVisionUpdate>,
) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let title_w = to_wide_null("Dota 2");

        let mut engine: Option<MomVisionEngine> = None;
        let mut model_sync_rx: Option<Receiver<Result<PathBuf, String>>> = None;
        let mut model_sync_started = false;
        let mut last_sync_status: Option<ModelSyncStatus> = None;

        let mut last_frame_hash: u64 = 0;
        let mut steady_hits: u8 = 0;
        let mut last_gsi_gold: Option<i32> = None;
        let mut last_rect: Option<(i32, i32, u32, u32)> = None;
        let mut last_fg = false;
        let mut last_shop_open = false;
        let mut last_reward_open = false;
        let mut last_socket_modal_open = false;
        let mut modal_close_streak: u8 = 0;
        let mut last_scan_skill_points = false;
        let mut last_probe_hud_plus_at = std::time::Instant::now() - Duration::from_secs(2);
        let mut last_factor: f64 = 1.0;
        let mut last_ocr_at = std::time::Instant::now() - Duration::from_secs(10);
        let mut sign_close_streak: u8 = 0;
        let mut last_frame_seq: u64 = 0;
        let mut prev_auras: Vec<String> = Vec::new();
        let mut hud_aura_streaks: std::collections::HashMap<String, u8> =
            std::collections::HashMap::new();
        let mut surface = WindowCaptureSurface::default();

        let notify = |tx: &Sender<MidwayVisionUpdate>, upd: MidwayVisionUpdate| {
            let _ = tx.send(upd);
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_MIDWAY_VISION,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        };

        let report_sync_status = |status: ModelSyncStatus,
                                      last_sync_status: &mut Option<ModelSyncStatus>,
                                      found: bool,
                                      fg: bool,
                                      rect: Option<(i32, i32, u32, u32)>| {
            if *last_sync_status != Some(status) {
                *last_sync_status = Some(status);
                notify(
                    &tx,
                    MidwayVisionUpdate {
                        dota_window_found: found,
                        dota_foreground: fg,
                        dota_client_rect: rect,
                        mom_analysis: None,
                        shop_closed_fast: false,
                        modal_closed_fast: false,
                        fast_hud_plus: None,
                        model_sync_status: Some(status),
                        teammates: None,
                        teammate_auras: None,
                    },
                );
            }
        };

        loop {
            // Poll background model download completion even while idle so hot-init is instant.
            if let Some(ref rx) = model_sync_rx {
                if let Ok(res) = rx.try_recv() {
                    model_sync_rx = None;
                    match res {
                        Ok(dir) => match MomVisionEngine::load_from_dir(&dir) {
                            Ok(eng) => {
                                engine = Some(eng);
                                report_sync_status(
                                    ModelSyncStatus::Ready,
                                    &mut last_sync_status,
                                    last_rect.is_some(),
                                    last_fg,
                                    last_rect,
                                );
                            }
                            Err(_) => {
                                model_sync_started = false;
                                model_download_approved.store(false, Ordering::Relaxed);
                                report_sync_status(
                                    ModelSyncStatus::Failed,
                                    &mut last_sync_status,
                                    last_rect.is_some(),
                                    last_fg,
                                    last_rect,
                                );
                            }
                        },
                        Err(_) => {
                            model_sync_started = false;
                            model_download_approved.store(false, Ordering::Relaxed);
                            report_sync_status(
                                ModelSyncStatus::Failed,
                                &mut last_sync_status,
                                last_rect.is_some(),
                                last_fg,
                                last_rect,
                            );
                        }
                    }
                }
            }

            if !midway_active.load(Ordering::Relaxed) {
                surface.stop();
                if last_fg || last_shop_open {
                    last_fg = false;
                    last_shop_open = false;
                    last_reward_open = false;
                    last_socket_modal_open = false;
                    modal_close_streak = 0;
                    sign_close_streak = 0;
                    last_frame_hash = 0;
                    steady_hits = 0;
                    notify(
                        &tx,
                        MidwayVisionUpdate {
                            dota_window_found: false,
                            dota_foreground: false,
                            dota_client_rect: None,
                            mom_analysis: None,
                            shop_closed_fast: false,
                            modal_closed_fast: false,
                            fast_hud_plus: None,
                            model_sync_status: None,
                            teammates: None,
                            teammate_auras: None,
                        },
                    );
                }
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }

            // Lazy-init PP-OCRv6 engine when Mode 2 is active; NEVER download without explicit user consent.
            if engine.is_none() && model_sync_rx.is_none() {
                match MomVisionEngine::load_auto() {
                    Ok(eng) => {
                        engine = Some(eng);
                        report_sync_status(
                            ModelSyncStatus::Ready,
                            &mut last_sync_status,
                            last_rect.is_some(),
                            last_fg,
                            last_rect,
                        );
                    }
                    Err(_) if model_download_approved.load(Ordering::Relaxed) && !model_sync_started => {
                        model_sync_started = true;
                        report_sync_status(
                            ModelSyncStatus::Syncing,
                            &mut last_sync_status,
                            last_rect.is_some(),
                            last_fg,
                            last_rect,
                        );
                        model_sync_rx = Some(spawn_models_sync_download());
                    }
                    Err(_) if !model_download_approved.load(Ordering::Relaxed) => {
                        if last_sync_status.is_none() {
                            report_sync_status(
                                ModelSyncStatus::Missing,
                                &mut last_sync_status,
                                last_rect.is_some(),
                                last_fg,
                                last_rect,
                            );
                        }
                    }
                    Err(_) => {}
                }
            }

            let dota_hwnd = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr())).ok() };
            let Some(dh) = dota_hwnd.filter(|h| !h.0.is_null()) else {
                surface.stop();
                if last_fg || last_shop_open || last_rect.is_some() {
                    last_fg = false;
                    last_shop_open = false;
                    last_reward_open = false;
                    last_socket_modal_open = false;
                    modal_close_streak = 0;
                    sign_close_streak = 0;
                    last_rect = None;
                    last_frame_hash = 0;
                    steady_hits = 0;
                    notify(
                        &tx,
                        MidwayVisionUpdate {
                            dota_window_found: false,
                            dota_foreground: false,
                            dota_client_rect: None,
                            mom_analysis: None,
                            shop_closed_fast: false,
                            modal_closed_fast: false,
                            fast_hud_plus: None,
                            model_sync_status: None,
                            teammates: None,
                            teammate_auras: None,
                        },
                    );
                }
                std::thread::sleep(Duration::from_millis(350));
                continue;
            };

            let iconic = unsafe { IsIconic(dh).as_bool() };
            let fg = unsafe { GetForegroundWindow() };
            let is_fg = !iconic && (fg == dh || fg == HWND(hwnd_raw as *mut _));

            if !is_fg {
                surface.stop();
                if last_fg || last_shop_open {
                    last_fg = false;
                    last_shop_open = false;
                    last_reward_open = false;
                    last_socket_modal_open = false;
                    modal_close_streak = 0;
                    sign_close_streak = 0;
                    last_frame_hash = 0;
                    steady_hits = 0;
                    notify(
                        &tx,
                        MidwayVisionUpdate {
                            dota_window_found: true,
                            dota_foreground: false,
                            dota_client_rect: last_rect,
                            mom_analysis: None,
                            shop_closed_fast: false,
                            modal_closed_fast: false,
                            fast_hud_plus: None,
                            model_sync_status: None,
                            teammates: None,
                            teammate_auras: None,
                        },
                    );
                }
                std::thread::sleep(Duration::from_millis(350));
                continue;
            }

            let mut cr = RECT::default();
            if unsafe { GetClientRect(dh, &mut cr) }.is_err() {
                surface.stop();
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            let cw = (cr.right - cr.left).max(0) as u32;
            let ch = (cr.bottom - cr.top).max(0) as u32;
            if cw < 800 || ch < 450 {
                surface.stop();
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            let mut origin = POINT { x: 0, y: 0 };
            unsafe {
                let _ = ClientToScreen(dh, &mut origin);
            }
            let cur_rect = (origin.x, origin.y, cw, ch);
            let rect_changed = last_rect != Some(cur_rect) || !last_fg;
            last_rect = Some(cur_rect);
            last_fg = true;

            let Some(ref eng) = engine else {
                if rect_changed {
                    notify(
                        &tx,
                        MidwayVisionUpdate {
                            dota_window_found: true,
                            dota_foreground: true,
                            dota_client_rect: Some(cur_rect),
                            mom_analysis: None,
                            shop_closed_fast: false,
                            modal_closed_fast: false,
                            fast_hud_plus: None,
                            model_sync_status: None,
                            teammates: None,
                            teammate_auras: None,
                        },
                    );
                }
                std::thread::sleep(Duration::from_millis(250));
                continue;
            };

            let frame_captured = surface.capture_window(dh, origin);
            let new_frame = surface.frame_seq != last_frame_seq;
            last_frame_seq = surface.frame_seq;
            let mut emitted_analysis: Option<MomFrameAnalysis> = None;
            let mut emitted_auras: Option<Vec<String>> = None;
            let mut wake_on_open = false;

            if frame_captured {
                // 40Hz–60Hz lightweight SHOP sign shutter (`<0.2ms`, zero full-frame copy):
                // - Shop close: confirm in 1–2 ticks (`<=33ms`) and clear overlay immediately without OCR!
                // - Shop open: wake OCR on the exact same tick (zero 250ms sleep penalty).
                let place = Place::of(PixelRect::new(0, 0, cw as i32, ch as i32));
                if let Some((sign_open, min_dist)) = surface.detect_shop_sign_fast(&place, cw, ch) {
                    if last_shop_open && !sign_open {
                        sign_close_streak = sign_close_streak.saturating_add(1);
                        if sign_close_streak >= 2 || (new_frame && min_dist > 22.0) {
                            last_shop_open = false;
                            sign_close_streak = 0;
                            last_scan_skill_points = false;
                            last_frame_hash = 0;
                            steady_hits = 0;
                            notify(
                                &tx,
                                MidwayVisionUpdate {
                                    dota_window_found: true,
                                    dota_foreground: true,
                                    dota_client_rect: Some(cur_rect),
                                    mom_analysis: None,
                                    shop_closed_fast: true,
                                    modal_closed_fast: false,
                                    fast_hud_plus: None,
                                    model_sync_status: None,
                                    teammates: None,
                                    teammate_auras: None,
                                },
                            );
                            std::thread::sleep(Duration::from_millis(25));
                            continue;
                        }
                    } else if sign_open {
                        sign_close_streak = 0;
                        if !last_shop_open {
                            wake_on_open = true;
                        }
                    } else {
                        sign_close_streak = 0;
                    }
                }

                // 60Hz lightweight `<0.3ms` Visitor / 3×3 Socket-Picker modal close shutter:
                // when either modal is open and its signature pixels disappear for 2 consecutive ticks
                // (`<=66ms`), immediately emit `modal_closed_fast` to clear ghost overlays without waiting
                // for the 240ms OCR cadence.
                if last_reward_open || last_socket_modal_open {
                    let modal_alive = if last_socket_modal_open {
                        surface.detect_socket_modal_alive_fast(&place, cw, ch)
                    } else {
                        surface.detect_visitor_modal_alive_fast(&place, cw, ch)
                    };
                    if !modal_alive {
                        modal_close_streak = modal_close_streak.saturating_add(1);
                        // Require 5 consecutive ticks (~80ms) before shuttering a modal so
                        // 1–2 frame hover animations or tooltip popups never cause overlay flicker.
                        if modal_close_streak >= 5 {
                            last_reward_open = false;
                            last_socket_modal_open = false;
                            modal_close_streak = 0;
                            last_frame_hash = 0;
                            steady_hits = 0;
                            notify(
                                &tx,
                                MidwayVisionUpdate {
                                    dota_window_found: true,
                                    dota_foreground: true,
                                    dota_client_rect: Some(cur_rect),
                                    mom_analysis: None,
                                    shop_closed_fast: false,
                                    modal_closed_fast: true,
                                    fast_hud_plus: None,
                                    model_sync_status: None,
                                    teammates: None,
                                    teammate_auras: None,
                                },
                            );
                            std::thread::sleep(Duration::from_millis(16));
                            continue;
                        }
                    } else {
                        modal_close_streak = 0;
                    }
                } else {
                    modal_close_streak = 0;
                }

                // Fast-path `<0.3ms` level-up `+` button scan at 40Hz (zero 240ms wait & zero OCR!):
                // 1. Immediate (<120ms) when GSI reports `ability_points > 0` while shop is closed.
                // 2. Ground-truth ~1s periodic probe during live match when GSI derived `free == 0`
                //    (catches unrecorded bonus skill levels / custom-mode GSI anomalies if real gold `+`
                //    buttons are visibly glowing on the bottom HUD).
                let (fast_want_skill, live_match_active) = shared_ctx
                    .lock()
                    .ok()
                    .map(|g| (g.ability_points > 0, g.gsi_gold_active))
                    .unwrap_or((false, false));
                let ground_truth_probe_due = live_match_active
                    && !fast_want_skill
                    && !last_shop_open
                    && !wake_on_open
                    && last_probe_hud_plus_at.elapsed() >= Duration::from_secs(1);
                if (fast_want_skill && !last_shop_open && !wake_on_open && !last_scan_skill_points)
                    || ground_truth_probe_due
                {
                    if ground_truth_probe_due {
                        last_probe_hud_plus_at = std::time::Instant::now();
                    }
                    let fast_btns = surface.scan_hud_plus_buttons_fast(&place, cw, ch);
                    if !fast_btns.is_empty() {
                        if fast_want_skill {
                            last_scan_skill_points = true;
                        }
                        notify(
                            &tx,
                            MidwayVisionUpdate {
                                dota_window_found: true,
                                dota_foreground: true,
                                dota_client_rect: Some(cur_rect),
                                mom_analysis: None,
                                shop_closed_fast: false,
                                modal_closed_fast: false,
                                fast_hud_plus: Some(fast_btns),
                                model_sync_status: None,
                                teammates: None,
                                teammate_auras: None,
                            },
                        );
                    }
                } else if !fast_want_skill {
                    last_scan_skill_points = false;
                }

                let ocr_interval = if last_shop_open {
                    Duration::from_millis(90)
                } else {
                    Duration::from_millis(240)
                };
                let ocr_due = wake_on_open || rect_changed || last_ocr_at.elapsed() >= ocr_interval;

                if ocr_due {
                    last_ocr_at = std::time::Instant::now();
                    if let Some(shot) = surface.slice_client_bgra_shot(cw, ch) {
                        let snap_ctx = shared_ctx
                            .lock()
                            .ok()
                            .map(|g| g.clone())
                            .unwrap_or_default();
                        let want_skill_plus = snap_ctx.ability_points > 0;
                        let wake_on_skill = want_skill_plus && !last_scan_skill_points;
                        // Whenever authoritative GSI gold changes (e.g. reroll / purchase),
                        // force one fresh OCR pass even if the sparse hash looks static.
                        if snap_ctx.gsi_gold_active && last_gsi_gold != Some(snap_ctx.gold) {
                            last_gsi_gold = Some(snap_ctx.gold);
                            last_frame_hash = 0;
                            steady_hits = 0;
                        }
                        let h = shot_sample_hash_bgra(&shot);
                        if !wake_on_open
                            && !wake_on_skill
                            && h != 0
                            && h == last_frame_hash
                            && steady_hits >= 2
                        {
                            // Frame completely static across >=2 scans: skip redundant OCR!
                        } else {
                            if h != 0 && h == last_frame_hash {
                                steady_hits = steady_hits.saturating_add(1);
                            } else {
                                last_frame_hash = h;
                                steady_hits = 1;
                            }

                            let my_bag = snap_ctx.bag.clone();
                            let bag_age = snap_ctx.bag_updated_at.elapsed();
                            let eff_factor = if snap_ctx.factor > 0.5 {
                                snap_ctx.factor
                            } else {
                                last_factor
                            };
                            let ctx = snap_ctx.to_mom_ctx();

                            if let Ok(mut analysis) = eng.analyze_shot_with_skill_points(
                                &shot,
                                &ctx,
                                eff_factor,
                                want_skill_plus,
                            ) {
                                last_scan_skill_points = want_skill_plus;
                                analysis.item_slots = snap_ctx.item_slots.clone();
                                last_shop_open = analysis.shop.open;
                                last_reward_open = analysis.reward.is_some();
                                last_socket_modal_open = analysis.socket_picker_scan.is_some();
                                if last_shop_open {
                                    sign_close_streak = 0;
                                }
                                if last_reward_open || last_socket_modal_open {
                                    modal_close_streak = 0;
                                }
                                if analysis.shop.factor > 0.5 {
                                    last_factor = analysis.shop.factor;
                                }
                                if let Ok(mut g) = shared_ctx.lock() {
                                    // Never overwrite authoritative Valve GSI gold with OCR shop.gold.
                                    if !g.gsi_gold_active {
                                        if let Some(gold) = analysis.shop.gold {
                                            g.gold = gold;
                                        }
                                    }
                                    if analysis.shop.factor > 0.5 {
                                        g.factor = analysis.shop.factor;
                                    }
                                    if let Some((r, _)) = analysis.round {
                                        g.round = r.clamp(1, 15);
                                    }
                                    for s in &analysis.souvenirs {
                                        if !g.souvs.contains(s) {
                                            g.souvs.push(s.clone());
                                        }
                                    }
                                    if !analysis.mates.is_empty() {
                                        g.team = analysis.mates.clone();
                                    }
                                }

                                // 2-frame confirmed teammate aura extraction when inspecting a teammate
                                let mut confirmed_auras: Vec<String> = Vec::new();
                                if !analysis.shop.open
                                    && !my_bag.is_empty()
                                    && bag_age >= Duration::from_millis(1500)
                                    && !analysis.teammate_inv.is_empty()
                                {
                                    let non_mine = analysis
                                        .teammate_inv
                                        .iter()
                                        .filter(|id| !my_bag.iter().any(|b| b == *id))
                                        .count();
                                    let mut auras = Vec::new();
                                    if non_mine >= 2 {
                                        for id in &analysis.teammate_inv {
                                            if let Some(g) = midway_db.aura_group_of(id) {
                                                if !auras.contains(&g.key) {
                                                    auras.push(g.key.clone());
                                                }
                                            }
                                        }
                                    }
                                    if !auras.is_empty() && auras == prev_auras {
                                        confirmed_auras.extend(auras.iter().cloned());
                                    }
                                    prev_auras = auras;
                                } else {
                                    prev_auras.clear();
                                }

                                // 3-frame confirmed passive HUD buff-bar friendly aura extraction
                                if !analysis.shop.open
                                    && analysis.reward.is_none()
                                    && analysis.socket_picker_scan.is_none()
                                    && analysis.visitor_item_picker_scan.is_none()
                                {
                                    let cur_set: std::collections::HashSet<&str> =
                                        analysis.hud_buff_auras.iter().map(|s| s.as_str()).collect();
                                    hud_aura_streaks.retain(|k, _| cur_set.contains(k.as_str()));
                                    for aura_key in &analysis.hud_buff_auras {
                                        let cnt = hud_aura_streaks
                                            .entry(aura_key.clone())
                                            .or_insert(0);
                                        *cnt = cnt.saturating_add(1).min(10);
                                        if *cnt >= 3 && !confirmed_auras.contains(aura_key) {
                                            confirmed_auras.push(aura_key.clone());
                                        }
                                    }
                                } else {
                                    hud_aura_streaks.clear();
                                }

                                if !confirmed_auras.is_empty() {
                                    emitted_auras = Some(confirmed_auras);
                                }

                                emitted_analysis = Some(analysis);
                            }
                        }
                    }
                }
            }

            if rect_changed || emitted_analysis.is_some() || emitted_auras.is_some() {
                notify(
                    &tx,
                    MidwayVisionUpdate {
                        dota_window_found: true,
                        dota_foreground: true,
                        dota_client_rect: Some(cur_rect),
                        mom_analysis: emitted_analysis,
                        shop_closed_fast: false,
                        modal_closed_fast: false,
                        fast_hud_plus: None,
                        model_sync_status: None,
                        teammates: None,
                        teammate_auras: emitted_auras,
                    },
                );
            }

            // 60Hz (16ms) shutter while shop or any modal is open for <=33-66ms instant close; 40Hz (25ms) otherwise in fg.
            let sleep_ms = if last_shop_open || last_reward_open || last_socket_modal_open {
                16
            } else {
                25
            };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    });
}
