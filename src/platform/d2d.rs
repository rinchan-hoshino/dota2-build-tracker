use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{GENERIC_WRITE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1,
    ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_CUSTOM,
    D2D1_DASH_STYLE_SOLID, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_LINE_JOIN_MITER, D2D1_LINE_JOIN_ROUND, D2D1_MAP_OPTIONS_READ, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::SHCreateMemStream;

use crate::core::atlas::PortraitAtlas;
use crate::platform::{
    to_wide_null, EMBEDDED_BRAND_ICON, EMBEDDED_MIDWAY_ITEMS, EMBEDDED_PORTRAIT_ATLAS,
};

#[inline]
pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (r as f32) / 255.0,
        g: (g as f32) / 255.0,
        b: (b as f32) / 255.0,
        a,
    }
}

pub struct GraphicsEngine {
    pub _d3d_device: ID3D11Device,
    pub dxgi_device: IDXGIDevice,
    pub dxgi_factory: IDXGIFactory2,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dwrite: IDWriteFactory,
    pub wic: IWICImagingFactory,
    pub dcomp: Option<IDCompositionDevice>,
    portrait_atlas: Option<PortraitAtlas<'static>>,
    portrait_cache: RefCell<HashMap<(u16, bool), ID2D1Bitmap1>>,
    item_atlas: Option<PortraitAtlas<'static>>,
    item_cache: RefCell<HashMap<u16, ID2D1Bitmap1>>,
    brand_icon_bitmap: RefCell<Option<ID2D1Bitmap1>>,
    dash_stroke_style: Option<ID2D1StrokeStyle>,
    round_stroke_style: Option<ID2D1StrokeStyle>,
}

impl GraphicsEngine {
    pub fn new() -> Result<Self, String> {
        Self::new_internal(true)
    }

    pub fn new_offscreen() -> Result<Self, String> {
        Self::new_internal(false)
    }

    fn new_internal(with_dcomp: bool) -> Result<Self, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("CoCreateInstance WICImagingFactory failed: {e}"))?;

            let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut d3d_device: Option<ID3D11Device> = None;
            let hr = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            );
            if hr.is_err() || d3d_device.is_none() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_device),
                    None,
                    None,
                )
                .map_err(|e| format!("D3D11CreateDevice (WARP fallback) failed: {e}"))?;
            }
            let d3d_device = d3d_device.ok_or("D3D11 device missing")?;
            let dxgi_device: IDXGIDevice = d3d_device
                .cast()
                .map_err(|e| format!("cast IDXGIDevice failed: {e}"))?;
            let adapter = dxgi_device
                .GetAdapter()
                .map_err(|e| format!("GetAdapter failed: {e}"))?;
            let dxgi_factory: IDXGIFactory2 = adapter
                .GetParent()
                .map_err(|e| format!("GetParent IDXGIFactory2 failed: {e}"))?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let d2d_device = d2d_factory
                .CreateDevice(&dxgi_device)
                .map_err(|e| format!("CreateDevice D2D failed: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;
            let dcomp = if with_dcomp {
                Some(
                    DCompositionCreateDevice(&dxgi_device)
                        .map_err(|e| format!("DCompositionCreateDevice failed: {e}"))?,
                )
            } else {
                None
            };

            let portrait_atlas = PortraitAtlas::parse(EMBEDDED_PORTRAIT_ATLAS).ok();
            let item_atlas = PortraitAtlas::parse(EMBEDDED_MIDWAY_ITEMS).ok();
            let dash_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_FLAT,
                endCap: D2D1_CAP_STYLE_FLAT,
                dashCap: D2D1_CAP_STYLE_FLAT,
                lineJoin: D2D1_LINE_JOIN_MITER,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                dashOffset: 0.0,
            };
            let dash_stroke_style =
                ID2D1Factory::CreateStrokeStyle(&d2d_factory, &dash_props, Some(&[4.5f32, 3.5f32]))
                    .ok();
            let round_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            };
            let round_stroke_style =
                ID2D1Factory::CreateStrokeStyle(&d2d_factory, &round_props, None).ok();

            Ok(Self {
                _d3d_device: d3d_device,
                dxgi_device,
                dxgi_factory,
                d2d_factory,
                d2d_device,
                dwrite,
                wic,
                dcomp,
                portrait_atlas,
                portrait_cache: RefCell::new(HashMap::new()),
                item_atlas,
                item_cache: RefCell::new(HashMap::new()),
                brand_icon_bitmap: RefCell::new(None),
                dash_stroke_style,
                round_stroke_style,
            })
        }
    }

    pub fn atlas_hero_count(&self) -> usize {
        self.portrait_atlas.as_ref().map_or(0, |a| a.len())
    }

    pub fn atlas_item_count(&self) -> usize {
        self.item_atlas.as_ref().map_or(0, |a| a.len())
    }

    /// Lazily decode an embedded Mode 2 item icon via WIC into a hardware `ID2D1Bitmap1`.
    pub fn get_or_load_item_icon(
        &self,
        dc: &ID2D1DeviceContext,
        icon_id: u16,
    ) -> Option<ID2D1Bitmap1> {
        if icon_id == 0 {
            return None;
        }
        if let Some(bmp) = self.item_cache.borrow().get(&icon_id) {
            return Some(bmp.clone());
        }
        let atlas = self.item_atlas.as_ref()?;
        let encoded = atlas.get(icon_id)?;
        let (w, h, pbgra) = self.decode_wic_pbgra(encoded).ok()?;

        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let size = D2D_SIZE_U {
            width: w,
            height: h,
        };
        let bmp = unsafe {
            dc.CreateBitmap(size, Some(pbgra.as_ptr() as *const _), w * 4, &props)
                .ok()?
        };
        self.item_cache.borrow_mut().insert(icon_id, bmp.clone());
        Some(bmp)
    }

    pub fn dash_style(&self) -> Option<&ID2D1StrokeStyle> {
        self.dash_stroke_style.as_ref()
    }

    pub fn round_style(&self) -> Option<&ID2D1StrokeStyle> {
        self.round_stroke_style.as_ref()
    }

    /// Lazily decode the embedded official `assets/icon.png` brand emblem via WIC into a cached `ID2D1Bitmap1`.
    pub fn get_or_load_brand_icon(&self, dc: &ID2D1DeviceContext) -> Option<ID2D1Bitmap1> {
        if let Some(ref bmp) = *self.brand_icon_bitmap.borrow() {
            return Some(bmp.clone());
        }
        let (w, h, pbgra) = self.decode_wic_pbgra(EMBEDDED_BRAND_ICON).ok()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let size = D2D_SIZE_U {
            width: w,
            height: h,
        };
        let bmp = unsafe {
            dc.CreateBitmap(size, Some(pbgra.as_ptr() as *const _), w * 4, &props)
                .ok()?
        };
        *self.brand_icon_bitmap.borrow_mut() = Some(bmp.clone());
        Some(bmp)
    }

    /// Render the official `assets/icon.png` brand icon at DIP coordinates `(x, y, w, h)`.
    pub fn draw_brand_icon(&self, dc: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32) -> bool {
        let Some(bmp) = self.get_or_load_brand_icon(dc) else {
            return false;
        };
        let dest = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            ID2D1RenderTarget::DrawBitmap(
                dc,
                &bmp,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        true
    }

    /// Lazily decode an embedded hero portrait via WIC into a hardware `ID2D1Bitmap1`.
    /// When `banned == true`, desaturates & darkens with subtle vignette in-place before upload.
    pub fn get_or_load_portrait(
        &self,
        dc: &ID2D1DeviceContext,
        hero_id: u16,
        banned: bool,
    ) -> Option<ID2D1Bitmap1> {
        let key = (hero_id, banned);
        if let Some(bmp) = self.portrait_cache.borrow().get(&key) {
            return Some(bmp.clone());
        }
        let atlas = self.portrait_atlas.as_ref()?;
        let encoded = atlas.get(hero_id)?;
        let (w, h, mut pbgra) = self.decode_wic_pbgra(encoded).ok()?;

        if banned {
            apply_ban_desaturate_vignette(&mut pbgra, w, h);
        }

        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let size = D2D_SIZE_U {
            width: w,
            height: h,
        };
        let bmp = unsafe {
            dc.CreateBitmap(size, Some(pbgra.as_ptr() as *const _), w * 4, &props)
                .ok()?
        };
        self.portrait_cache.borrow_mut().insert(key, bmp.clone());
        Some(bmp)
    }

    fn decode_wic_pbgra(&self, bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
        unsafe {
            let stream = SHCreateMemStream(Some(bytes))
                .ok_or_else(|| "SHCreateMemStream failed".to_string())?;
            let decoder = self
                .wic
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
                .map_err(|e| format!("WIC CreateDecoderFromStream failed: {e}"))?;
            let frame = decoder
                .GetFrame(0)
                .map_err(|e| format!("WIC GetFrame(0) failed: {e}"))?;
            let converter = self
                .wic
                .CreateFormatConverter()
                .map_err(|e| format!("WIC CreateFormatConverter failed: {e}"))?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeMedianCut,
                )
                .map_err(|e| format!("WIC converter Initialize failed: {e}"))?;

            let mut w = 0u32;
            let mut h = 0u32;
            converter
                .GetSize(&mut w, &mut h)
                .map_err(|e| format!("WIC GetSize failed: {e}"))?;
            let stride = w * 4;
            let mut buf = vec![0u8; (stride as usize) * (h as usize)];
            converter
                .CopyPixels(std::ptr::null(), stride, &mut buf)
                .map_err(|e| format!("WIC CopyPixels failed: {e}"))?;
            Ok((w, h, buf))
        }
    }

    /// Render directly via hardware/WARP Direct2D + DirectWrite into an offscreen BGRA surface
    /// and save straight to a crisp PNG via WIC (zero window, zero desktop interruption).
    pub fn render_offscreen_png<F>(
        &self,
        path: &Path,
        w_dip: f32,
        h_dip: f32,
        dpi: f32,
        draw: F,
    ) -> Result<(u32, u32), String>
    where
        F: FnOnce(&ID2D1DeviceContext),
    {
        let (w, h, bgra) = self.render_offscreen_bgra(w_dip, h_dip, dpi, draw)?;
        self.save_bgra_png(path, w, h, &bgra)?;
        Ok((w, h))
    }

    pub fn render_offscreen_bgra<F>(
        &self,
        w_dip: f32,
        h_dip: f32,
        dpi: f32,
        draw: F,
    ) -> Result<(u32, u32, Vec<u8>), String>
    where
        F: FnOnce(&ID2D1DeviceContext),
    {
        let scale = dpi / 96.0;
        let w_px = (w_dip * scale).round().max(1.0) as u32;
        let h_px = (h_dip * scale).round().max(1.0) as u32;
        unsafe {
            let dc = self
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("CreateDeviceContext failed: {e}"))?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.SetDpi(dpi, dpi);

            let size = D2D_SIZE_U {
                width: w_px,
                height: h_px,
            };
            let target_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target_bmp = dc
                .CreateBitmap(size, None, 0, &target_props)
                .map_err(|e| format!("CreateBitmap target failed: {e}"))?;
            dc.SetTarget(&target_bmp);

            dc.BeginDraw();
            dc.Clear(Some(&rgba(9, 11, 14, 1.0)));
            draw(&dc);
            dc.EndDraw(None, None)
                .map_err(|e| format!("EndDraw failed: {e}"))?;
            dc.SetTarget(None);

            let read_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let cpu_bmp = dc
                .CreateBitmap(size, None, 0, &read_props)
                .map_err(|e| format!("CreateBitmap cpu_read failed: {e}"))?;
            cpu_bmp
                .CopyFromBitmap(None, &target_bmp, None)
                .map_err(|e| format!("CopyFromBitmap failed: {e}"))?;

            let mapped = cpu_bmp
                .Map(D2D1_MAP_OPTIONS_READ)
                .map_err(|e| format!("Map failed: {e}"))?;
            let pitch = mapped.pitch as usize;
            let row_bytes = (w_px as usize) * 4;
            let mut bgra = Vec::with_capacity(row_bytes * (h_px as usize));
            for y in 0..h_px as usize {
                let row_ptr = mapped.bits.add(y * pitch);
                let row = std::slice::from_raw_parts(row_ptr, row_bytes);
                bgra.extend_from_slice(row);
            }
            let _ = cpu_bmp.Unmap();
            Ok((w_px, h_px, bgra))
        }
    }

    pub fn save_bgra_png(&self, path: &Path, w: u32, h: u32, bgra: &[u8]) -> Result<(), String> {
        let path_str = path.to_string_lossy();
        let path_w = to_wide_null(&path_str);
        unsafe {
            let stream = self
                .wic
                .CreateStream()
                .map_err(|e| format!("WIC CreateStream failed: {e}"))?;
            stream
                .InitializeFromFilename(PCWSTR(path_w.as_ptr()), GENERIC_WRITE.0)
                .map_err(|e| format!("WIC InitializeFromFilename failed: {e}"))?;
            let encoder = self
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .map_err(|e| format!("WIC CreateEncoder PNG failed: {e}"))?;
            encoder
                .Initialize(&stream, WICBitmapEncoderNoCache)
                .map_err(|e| format!("WIC encoder Initialize failed: {e}"))?;

            let mut frame = None;
            let mut props = None;
            encoder
                .CreateNewFrame(&mut frame, &mut props)
                .map_err(|e| format!("WIC CreateNewFrame failed: {e}"))?;
            let frame = frame.ok_or("WIC frame missing")?;
            frame
                .Initialize(props.as_ref())
                .map_err(|e| format!("WIC frame Initialize failed: {e}"))?;
            frame
                .SetSize(w, h)
                .map_err(|e| format!("WIC frame SetSize failed: {e}"))?;
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            frame
                .SetPixelFormat(&mut fmt)
                .map_err(|e| format!("WIC frame SetPixelFormat failed: {e}"))?;
            frame
                .WritePixels(h, w * 4, bgra)
                .map_err(|e| format!("WIC frame WritePixels failed: {e}"))?;
            frame
                .Commit()
                .map_err(|e| format!("WIC frame Commit failed: {e}"))?;
            encoder
                .Commit()
                .map_err(|e| format!("WIC encoder Commit failed: {e}"))?;
            Ok(())
        }
    }

    pub fn create_text_format(
        &self,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        align: DWRITE_TEXT_ALIGNMENT,
        valign: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
    ) -> Result<IDWriteTextFormat, String> {
        self.create_text_format_with_family(
            "Microsoft YaHei UI",
            size,
            weight,
            align,
            valign,
            wrap,
            !wrap,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_text_format_with_family(
        &self,
        family_name: &str,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        align: DWRITE_TEXT_ALIGNMENT,
        valign: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
        ellipsis_trim: bool,
    ) -> Result<IDWriteTextFormat, String> {
        let family = to_wide_null(family_name);
        let locale = to_wide_null("zh-CN");
        unsafe {
            let fmt = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
                .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
            let _ = fmt.SetTextAlignment(align);
            let _ = fmt.SetParagraphAlignment(valign);
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if !wrap && ellipsis_trim {
                if let Ok(ellipsis) = self.dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let trim = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = fmt.SetTrimming(&trim, &ellipsis);
                }
            }
            Ok(fmt)
        }
    }

    pub fn create_text_layout(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
    ) -> Result<IDWriteTextLayout, String> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.dwrite
                .CreateTextLayout(&wide, format, max_w.max(1.0), max_h.max(1.0))
                .map_err(|e| format!("CreateTextLayout failed: {e}"))
        }
    }

    pub fn measure_text(&self, text: &str, format: &IDWriteTextFormat, max_w: f32) -> (f32, f32) {
        if let Ok(layout) = self.create_text_layout(text, format, max_w, 4096.0) {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
                return (metrics.widthIncludingTrailingWhitespace, metrics.height);
            }
        }
        (0.0, 0.0)
    }

    pub fn create_chamfer_geometry(
        &self,
        r: D2D_RECT_F,
        chamfer: f32,
    ) -> Result<ID2D1PathGeometry, String> {
        let c = chamfer
            .min((r.right - r.left) * 0.45)
            .min((r.bottom - r.top) * 0.45)
            .max(0.0);
        let pts = [
            D2D_POINT_2F {
                x: r.left + c,
                y: r.top,
            },
            D2D_POINT_2F {
                x: r.right - c,
                y: r.top,
            },
            D2D_POINT_2F {
                x: r.right,
                y: r.top + c,
            },
            D2D_POINT_2F {
                x: r.right,
                y: r.bottom - c,
            },
            D2D_POINT_2F {
                x: r.right - c,
                y: r.bottom,
            },
            D2D_POINT_2F {
                x: r.left + c,
                y: r.bottom,
            },
            D2D_POINT_2F {
                x: r.left,
                y: r.bottom - c,
            },
            D2D_POINT_2F {
                x: r.left,
                y: r.top + c,
            },
        ];
        unsafe {
            let geom = self
                .d2d_factory
                .CreatePathGeometry()
                .map_err(|e| format!("CreatePathGeometry failed: {e}"))?;
            let sink = geom
                .Open()
                .map_err(|e| format!("PathGeometry Open failed: {e}"))?;
            sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&pts[1..]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()
                .map_err(|e| format!("PathGeometry Close failed: {e}"))?;
            Ok(geom.into())
        }
    }
}

/// Desaturate and darken a PBGRA portrait in-place with a subtle dark vignette for banned slots.
fn apply_ban_desaturate_vignette(pbgra: &mut [u8], w: u32, h: u32) {
    let wf = (w.max(1)) as f32;
    let hf = (h.max(1)) as f32;
    for y in 0..h {
        let ny = ((y as f32 + 0.5) / hf - 0.5) * 2.0;
        for x in 0..w {
            let nx = ((x as f32 + 0.5) / wf - 0.5) * 2.0;
            let dist2 = (nx * nx + ny * ny).min(1.8);
            let vig = (1.0 - dist2 * 0.24).clamp(0.55, 1.0);
            let idx = ((y * w + x) * 4) as usize;
            let b = pbgra[idx] as f32;
            let g = pbgra[idx + 1] as f32;
            let r = pbgra[idx + 2] as f32;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let gain = 0.46 * vig;
            pbgra[idx] = ((luma * 0.85 + b * 0.15) * gain).clamp(0.0, 255.0) as u8;
            pbgra[idx + 1] = ((luma * 0.85 + g * 0.15) * gain).clamp(0.0, 255.0) as u8;
            pbgra[idx + 2] = ((luma * 0.85 + r * 0.15) * gain).clamp(0.0, 255.0) as u8;
            pbgra[idx + 3] = 255;
        }
    }
}

pub struct DCompTarget {
    pub dc: ID2D1DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    pub _target: IDCompositionTarget,
    pub _visual: IDCompositionVisual,
    pub bitmap: Option<ID2D1Bitmap1>,
    pub width_px: u32,
    pub height_px: u32,
    pub dpi: f32,
}

impl DCompTarget {
    pub fn new(
        gfx: &GraphicsEngine,
        hwnd: HWND,
        width_px: u32,
        height_px: u32,
        dpi: f32,
    ) -> Result<Self, String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        unsafe {
            let dc = gfx
                .d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("CreateDeviceContext failed: {e}"))?;
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.SetDpi(dpi, dpi);

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swap_chain = gfx
                .dxgi_factory
                .CreateSwapChainForComposition(&gfx.dxgi_device, &desc, None)
                .map_err(|e| format!("CreateSwapChainForComposition failed: {e}"))?;

            let dcomp = gfx
                .dcomp
                .as_ref()
                .ok_or("DirectComposition not initialized")?;
            let target = dcomp
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| format!("CreateTargetForHwnd failed: {e}"))?;
            let visual = dcomp
                .CreateVisual()
                .map_err(|e| format!("CreateVisual failed: {e}"))?;
            visual
                .SetContent(&swap_chain)
                .map_err(|e| format!("SetContent failed: {e}"))?;
            target
                .SetRoot(&visual)
                .map_err(|e| format!("SetRoot failed: {e}"))?;
            dcomp
                .Commit()
                .map_err(|e| format!("DComp Commit failed: {e}"))?;

            let mut out = Self {
                dc,
                swap_chain,
                _target: target,
                _visual: visual,
                bitmap: None,
                width_px: w,
                height_px: h,
                dpi,
            };
            out.bind_backbuffer()?;
            Ok(out)
        }
    }

    fn bind_backbuffer(&mut self) -> Result<(), String> {
        unsafe {
            let surface: IDXGISurface = self
                .swap_chain
                .GetBuffer(0)
                .map_err(|e| format!("GetBuffer(0) failed: {e}"))?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self
                .dc
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))
                .map_err(|e| format!("CreateBitmapFromDxgiSurface failed: {e}"))?;
            self.dc.SetTarget(&bmp);
            self.dc.SetDpi(self.dpi, self.dpi);
            self.bitmap = Some(bmp);
            Ok(())
        }
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi: f32) -> Result<(), String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        if w == self.width_px && h == self.height_px && (dpi - self.dpi).abs() < 0.1 {
            return Ok(());
        }
        unsafe {
            self.dc.SetTarget(None);
            self.bitmap = None;
            self.swap_chain
                .ResizeBuffers(2, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default())
                .map_err(|e| format!("ResizeBuffers failed: {e}"))?;
            self.width_px = w;
            self.height_px = h;
            self.dpi = dpi;
            self.bind_backbuffer()
        }
    }

    pub fn begin_frame(&self) {
        unsafe {
            self.dc.BeginDraw();
            self.dc.Clear(Some(&rgba(0, 0, 0, 0.0)));
        }
    }

    pub fn end_frame(&self, gfx: &GraphicsEngine) -> bool {
        unsafe {
            let end_ok = self.dc.EndDraw(None, None).is_ok();
            let pres_ok = self.swap_chain.Present(0, DXGI_PRESENT(0)).is_ok();
            let dcomp_ok = gfx
                .dcomp
                .as_ref()
                .map_or(true, |dcomp| dcomp.Commit().is_ok());
            end_ok && pres_ok && dcomp_ok
        }
    }
}

/// Lightweight DirectComposition renderer for the dedicated floating `[ClickThrough]` HWND (Window 3).
/// Driven 1:1 by `core::ui_nav::CtButtonVisualSpec` for pixel parity with Window 2 GPUI chrome:
/// - Expanded (`24x24`): circular Forged Gold medallion (`Ø24`, `1px` gold border) + `12x12` cursor vector.
/// - Collapsed (`38x20`): `r=2` rounded Forged Gold pill (`1px` gold border) + `Segoe UI 9.0px SemiBold`.
pub struct ClickThroughBtnRenderer {
    target: DCompTarget,
}

impl ClickThroughBtnRenderer {
    pub fn new(
        gfx: &GraphicsEngine,
        hwnd: HWND,
        phys_w: u32,
        phys_h: u32,
        dpi: f32,
    ) -> Result<Self, String> {
        let target = DCompTarget::new(gfx, hwnd, phys_w, phys_h, dpi)?;
        Ok(Self { target })
    }

    pub fn resize(&mut self, phys_w: u32, phys_h: u32, dpi: f32) -> Result<(), String> {
        self.target.resize(phys_w, phys_h, dpi)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        gfx: &GraphicsEngine,
        scale: f32,
        lang: crate::core::i18n::Language,
        mode: crate::core::model::AppMode,
        collapsed: bool,
        hovered: bool,
        pressed: bool,
    ) -> bool {
        use crate::core::i18n::{tr, UiKey};
        use crate::core::model::OpacityPreset;
        use crate::core::ui_nav::{
            CtButtonVisualSpec, CtVisualState, Rgba8, CT_CURSOR_POLY, CT_CURSOR_STROKE_W,
            CT_CURSOR_TAIL, CT_CURSOR_VIEWBOX,
        };
        use windows::Win32::Graphics::DirectWrite::{
            DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        };

        let to_d2d = |c: Rgba8| rgba(c.r, c.g, c.b, c.a);
        let state = if pressed {
            CtVisualState::OnPressed
        } else if hovered {
            CtVisualState::OnHover
        } else {
            CtVisualState::On
        };
        let spec = CtButtonVisualSpec::resolve(mode, collapsed, state, OpacityPreset::Standard);
        let bg = to_d2d(spec.bg);
        let border = to_d2d(spec.border);
        let fg = to_d2d(spec.fg);

        let s = scale.max(0.5);
        let dip_w = (self.target.width_px as f32) / s;
        let dip_h = (self.target.height_px as f32) / s;

        self.target.begin_frame();
        if !collapsed {
            // Expanded 24x24 Forged Gold circular medallion: outer edge matches Ø24 exactly.
            let cx = dip_w * 0.5;
            let cy = dip_h * 0.5;
            let radius = (dip_w.min(dip_h) * 0.5 - 0.5).max(1.0);
            fill_circle(&self.target.dc, cx, cy, radius, bg);
            stroke_circle(&self.target.dc, cx, cy, radius, border, 1.0);

            // Exact 12x12 vector cursor icon matching `gpui_theme::icons::CLICK_THROUGH` (`16 -> 12`).
            let icon_sz = 12.0f32;
            let ox = (dip_w - icon_sz) * 0.5;
            let oy = (dip_h - icon_sz) * 0.5 + spec.press_offset_y_dip;
            let k = icon_sz / CT_CURSOR_VIEWBOX;
            let stroke_w = CT_CURSOR_STROKE_W * k;
            let poly: Vec<D2D_POINT_2F> = CT_CURSOR_POLY
                .iter()
                .map(|&(px, py)| D2D_POINT_2F {
                    x: ox + px * k,
                    y: oy + py * k,
                })
                .collect();
            unsafe {
                if let (Ok(geom), Ok(b)) =
                    (gfx.d2d_factory.CreatePathGeometry(), brush(&self.target.dc, fg))
                {
                    if let Ok(sink) = geom.Open() {
                        sink.BeginFigure(poly[0], D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLines(&poly[1..]);
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            self.target
                                .dc
                                .DrawGeometry(&geom, &b, stroke_w, gfx.round_style());
                        }
                    }
                    let t0 = D2D_POINT_2F {
                        x: ox + CT_CURSOR_TAIL[0].0 * k,
                        y: oy + CT_CURSOR_TAIL[0].1 * k,
                    };
                    let t1 = D2D_POINT_2F {
                        x: ox + CT_CURSOR_TAIL[1].0 * k,
                        y: oy + CT_CURSOR_TAIL[1].1 * k,
                    };
                    self.target
                        .dc
                        .DrawLine(t0, t1, &b, stroke_w, gfx.round_style());
                }
            }
        } else {
            // Collapsed 38x20 Forged Gold rounded pill: outer r=2.0 with 1.0px stroke (inner r=1.5).
            let r = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: (dip_w - 0.5).max(1.0),
                bottom: (dip_h - 0.5).max(1.0),
            };
            fill_round_rect(&self.target.dc, r, 1.5, bg);
            stroke_round_rect(&self.target.dc, r, 1.5, border, 1.0);

            let label = tr(lang, UiKey::ClickThrough);
            let text_r = D2D_RECT_F {
                left: r.left,
                top: r.top + spec.press_offset_y_dip,
                right: r.right,
                bottom: r.bottom + spec.press_offset_y_dip,
            };
            if let Ok(fmt) = gfx.create_text_format_with_family(
                "Segoe UI",
                9.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
            ) {
                draw_text_simple(&self.target.dc, gfx, label, &fmt, text_r, fg);
            }
        }
        self.target.end_frame(gfx)
    }
}

pub fn brush(dc: &ID2D1DeviceContext, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush, String> {
    unsafe {
        let rt: &ID2D1RenderTarget = dc;
        rt.CreateSolidColorBrush(&color, None)
            .map_err(|e| format!("CreateSolidColorBrush failed: {e}"))
    }
}

pub fn fill_rect(dc: &ID2D1DeviceContext, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
    if let Ok(b) = brush(dc, color) {
        unsafe {
            dc.FillRectangle(&rect, &b);
        }
    }
}

pub fn stroke_rect(
    dc: &ID2D1DeviceContext,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
    stroke_width: f32,
) {
    if let Ok(b) = brush(dc, color) {
        unsafe {
            dc.DrawRectangle(&rect, &b, stroke_width, None);
        }
    }
}

pub fn fill_chamfer_rect(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    rect: D2D_RECT_F,
    chamfer: f32,
    color: D2D1_COLOR_F,
) {
    if chamfer <= 0.1 {
        fill_rect(dc, rect, color);
        return;
    }
    if let (Ok(geom), Ok(b)) = (gfx.create_chamfer_geometry(rect, chamfer), brush(dc, color)) {
        unsafe {
            dc.FillGeometry(&geom, &b, None);
        }
    }
}

pub fn fill_linear_gradient_v(
    dc: &ID2D1DeviceContext,
    rect: D2D_RECT_F,
    top_color: D2D1_COLOR_F,
    bottom_color: D2D1_COLOR_F,
) {
    let stops_data = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: top_color,
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: bottom_color,
        },
    ];
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: D2D_POINT_2F {
            x: rect.left,
            y: rect.top,
        },
        endPoint: D2D_POINT_2F {
            x: rect.left,
            y: rect.bottom,
        },
    };
    unsafe {
        if let Ok(stops) = ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops_data,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            if let Ok(gb) = dc.CreateLinearGradientBrush(&props, None, &stops) {
                dc.FillRectangle(&rect, &gb);
            }
        }
    }
}

pub fn fill_diamond(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    cx: f32,
    cy: f32,
    r: f32,
    color: D2D1_COLOR_F,
) {
    let pts = [
        D2D_POINT_2F { x: cx, y: cy - r },
        D2D_POINT_2F { x: cx + r, y: cy },
        D2D_POINT_2F { x: cx, y: cy + r },
        D2D_POINT_2F { x: cx - r, y: cy },
    ];
    unsafe {
        if let (Ok(geom), Ok(b)) = (gfx.d2d_factory.CreatePathGeometry(), brush(dc, color)) {
            if let Ok(sink) = geom.Open() {
                sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&pts[1..]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    dc.FillGeometry(&geom, &b, None);
                }
            }
        }
    }
}

/// Draw a cached 16:9 hero portrait bitmap into `dest`.
/// When `banned == true`, uses the desaturated/darkened texture and overlays a crisp
/// Dota 2 crimson diagonal slash with dark contrast under-stroke.
pub fn draw_hero_portrait(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    hero_id: u16,
    dest: D2D_RECT_F,
    banned: bool,
) -> bool {
    let Some(bmp) = gfx.get_or_load_portrait(dc, hero_id, banned) else {
        return false;
    };
    unsafe {
        ID2D1RenderTarget::DrawBitmap(
            dc,
            &bmp,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
    if banned {
        let inset = 2.0f32;
        draw_line(
            dc,
            dest.left + inset,
            dest.bottom - inset,
            dest.right - inset,
            dest.top + inset,
            rgba(16, 6, 6, 0.92),
            3.2,
        );
        draw_line(
            dc,
            dest.left + inset,
            dest.bottom - inset,
            dest.right - inset,
            dest.top + inset,
            rgba(184, 50, 42, 0.96),
            1.7,
        );
    }
    true
}

pub fn fill_round_rect(
    dc: &ID2D1DeviceContext,
    rect: D2D_RECT_F,
    radius: f32,
    color: D2D1_COLOR_F,
) {
    if let Ok(b) = brush(dc, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            dc.FillRoundedRectangle(&rr, &b);
        }
    }
}

pub fn stroke_round_rect(
    dc: &ID2D1DeviceContext,
    rect: D2D_RECT_F,
    radius: f32,
    color: D2D1_COLOR_F,
    stroke_width: f32,
) {
    if let Ok(b) = brush(dc, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            dc.DrawRoundedRectangle(&rr, &b, stroke_width, None);
        }
    }
}

pub fn draw_line(
    dc: &ID2D1DeviceContext,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: D2D1_COLOR_F,
    width: f32,
) {
    if let Ok(b) = brush(dc, color) {
        unsafe {
            dc.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: y1 },
                &b,
                width,
                None,
            );
        }
    }
}

pub fn draw_text_simple(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    let w = (rect.right - rect.left).max(1.0);
    let h = (rect.bottom - rect.top).max(1.0);
    if let (Ok(layout), Ok(b)) = (gfx.create_text_layout(text, fmt, w, h), brush(dc, color)) {
        unsafe {
            dc.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                &layout,
                &b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }
}

/// Draw a cached Mode 2 item icon bitmap into `dest`.
pub fn draw_item_icon(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    icon_id: u16,
    dest: D2D_RECT_F,
) -> bool {
    let Some(bmp) = gfx.get_or_load_item_icon(dc, icon_id) else {
        return false;
    };
    unsafe {
        ID2D1RenderTarget::DrawBitmap(
            dc,
            &bmp,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
    true
}

pub fn stroke_dashed_rect(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
    stroke_width: f32,
) {
    if let Ok(b) = brush(dc, color) {
        unsafe {
            dc.DrawRectangle(&rect, &b, stroke_width, gfx.dash_style());
        }
    }
}

pub fn fill_circle(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    r: f32,
    color: D2D1_COLOR_F,
) {
    if let Ok(b) = brush(dc, color) {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            dc.FillEllipse(&ell, &b);
        }
    }
}

pub fn stroke_circle(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    r: f32,
    color: D2D1_COLOR_F,
    stroke_width: f32,
) {
    if let Ok(b) = brush(dc, color) {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            dc.DrawEllipse(&ell, &b, stroke_width, None);
        }
    }
}

pub fn point_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}
