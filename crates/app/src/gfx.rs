//! Direct3D 11 drawing: swap chain, composition with the video below, and the tile cache on the graphics card.
use cp_core::pyramid::{Doc, Key, PAD, TEX, TILE};
use std::collections::HashMap;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{HANDLE, HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

/// Small arrays, because creating one takes time and must fit between two frames.
const SLICES: u32 = 32;
const ARRAYS: usize = 16;
/// A tile fades in over this many seconds.
const FADE: f64 = 0.08;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GpuTile { c: [f32; 8], uv: [f32; 4], array: u32, slice: u32, fade: f32, ratio: f32 }
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Frame { view: [f32; 2], flags: u32, first: u32, back0: [f32; 4], back1: [f32; 4] }

struct Slot { array: usize, slice: u32, born: f64, used: u64, exact: bool }

/// Maps image pixels to screen pixels: (a*x + c*y + e, b*x + d*y + f).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine { pub a: f64, pub b: f64, pub c: f64, pub d: f64, pub e: f64, pub f: f64 }
impl Affine {
    pub fn at(&self, x: f64, y: f64) -> (f64, f64) { (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f) }
    pub fn inverse(&self) -> Affine {
        let det = self.a * self.d - self.b * self.c;
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Affine { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) }
    }
    pub fn scale(&self) -> f64 { (self.a * self.d - self.b * self.c).abs().sqrt() }
    /// For one of the 8 EXIF orientations of a `w` x `h` image shown at `off` with `zoom`.
    pub fn oriented(o: u8, w: f64, h: f64, zoom: f64, off: (f64, f64)) -> Affine {
        let (a, b, c, d, e, f) = match o {
            2 => (-1.0, 0.0, 0.0, 1.0, w, 0.0),
            3 => (-1.0, 0.0, 0.0, -1.0, w, h),
            4 => (1.0, 0.0, 0.0, -1.0, 0.0, h),
            5 => (0.0, 1.0, 1.0, 0.0, 0.0, 0.0),
            6 => (0.0, 1.0, -1.0, 0.0, h, 0.0),
            7 => (0.0, -1.0, -1.0, 0.0, h, w),
            8 => (0.0, -1.0, 1.0, 0.0, 0.0, w),
            _ => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        };
        Affine { a: a * zoom, b: b * zoom, c: c * zoom, d: d * zoom, e: e * zoom + off.0, f: f * zoom + off.1 }
    }
}

pub struct Gfx {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    dxgi: IDXGIDevice,
    swap: Option<IDXGISwapChain2>,
    pub waitable: HANDLE,
    rtv: Option<ID3D11RenderTargetView>,
    pub size: (u32, u32),
    overlay: bool,
    attached: bool,
    /// The slow but quickly started software device.
    pub soft: bool,
    luts: HashMap<u64, ID3D11ShaderResourceView>,
    flat: Option<(ID3D11Texture2D, ID3D11ShaderResourceView, u32, u32)>,
    ps_flat: ID3D11PixelShader,
    raster: ID3D11RasterizerState,
    mip: ID3D11SamplerState,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    frame_cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    inst: Option<(ID3D11Buffer, ID3D11ShaderResourceView, usize)>,
    arrays: Vec<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    free: Vec<(usize, u32)>,
    tiles: HashMap<(u64, Key), Slot>,
    frame: u64,
    d2d_dev: Option<ID2D1Device>,
    pub d2d: Option<ID2D1DeviceContext>,
    d2d_target: Option<ID2D1Bitmap1>,
    /// Tiles thrown out since the app last looked.
    pub evicted: Vec<(u64, Key)>,
}

const SWAP_FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

/// The window's layers: the video at the bottom, our own picture and controls above it.
pub struct Comp { dev: IDCompositionDevice, _target: IDCompositionTarget, root: IDCompositionVisual, main: IDCompositionVisual, video: IDCompositionVisual }
impl Comp {
    pub fn new(hwnd: HWND) -> Result<Comp> {
        unsafe {
            let dev: IDCompositionDevice = DCompositionCreateDevice(None::<&IDXGIDevice>)?;
            let target = dev.CreateTargetForHwnd(hwnd, true)?;
            let (root, main, video) = (dev.CreateVisual()?, dev.CreateVisual()?, dev.CreateVisual()?);
            root.AddVisual(&main, true, None)?;
            target.SetRoot(&root)?;
            Ok(Comp { dev, _target: target, root, main, video })
        }
    }
    /// Puts a swap chain of the video player under ours (or removes it).
    pub fn set_video(&self, swap: Option<*mut std::ffi::c_void>) -> Result<()> {
        unsafe {
            let _ = self.root.RemoveVisual(&self.video);
            match swap {
                Some(p) => {
                    let s = IDXGISwapChain::from_raw_borrowed(&p).ok_or_else(windows::core::Error::empty)?;
                    self.video.SetContent(s)?;
                    self.root.AddVisual(&self.video, false, &self.main)?;
                }
                None => self.video.SetContent(None)?,
            }
            self.dev.Commit()
        }
    }
    pub fn clear(&self) { unsafe { let _ = self.main.SetContent(None); let _ = self.dev.Commit(); } }
}

pub struct Device(ID3D11Device, ID3D11DeviceContext, bool);
// SAFETY: a fresh Direct3D 11 device may be handed to another thread before anyone uses its context.
unsafe impl Send for Device {}
impl Device {
    /// The real graphics card takes a third of a second to start, the software one 25 ms.
    pub fn start(soft: bool) -> Result<Device> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            let kind = if soft { D3D_DRIVER_TYPE_WARP } else { D3D_DRIVER_TYPE_HARDWARE };
            D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            Ok(Device(dev.unwrap(), ctx.unwrap(), soft))
        }
    }
    pub fn best() -> Result<Device> { Device::start(false).or_else(|_| Device::start(true)) }
}

impl Gfx {
    pub fn new(device: Device) -> Result<Gfx> {
        unsafe {
            let Device(dev, ctx, soft) = device;
            let dxgi: IDXGIDevice = dev.cast()?;
            let (mut vs, mut ps, mut ps_flat) = (None, None, None);
            dev.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs_tile.cso")), None, Some(&mut vs))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ps_tile.cso")), None, Some(&mut ps))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ps_flat.cso")), None, Some(&mut ps_flat))?;
            let mut cb = None;
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of::<Frame>() as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            let mut sampler = None;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: 0.0, ComparisonFunc: D3D11_COMPARISON_NEVER, ..Default::default() }, Some(&mut sampler))?;
            let mut mip = None;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_ANISOTROPIC, MaxAnisotropy: 4, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ComparisonFunc: D3D11_COMPARISON_NEVER, ..Default::default() }, Some(&mut mip))?;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC { BlendEnable: true.into(), SrcBlend: D3D11_BLEND_SRC_ALPHA, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD, SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: 15 };
            // Mirrored pictures show their back side, so nothing may be skipped.
            let mut raster = None;
            dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ..Default::default() }, Some(&mut raster))?;
            let mut blend = None;
            dev.CreateBlendState(&bd, Some(&mut blend))?;
            Ok(Gfx { dev, ctx, dxgi, swap: None, waitable: HANDLE::default(), rtv: None, size: (0, 0), overlay: false, attached: false, soft, luts: HashMap::new(), flat: None, ps_flat: ps_flat.unwrap(), raster: raster.unwrap(), mip: mip.unwrap(), vs: vs.unwrap(), ps: ps.unwrap(), frame_cb: cb.unwrap(), sampler: sampler.unwrap(), blend: blend.unwrap(), inst: None, arrays: vec![], free: vec![], tiles: HashMap::new(), frame: 1, d2d_dev: None, d2d: None, d2d_target: None, evicted: vec![] })
        }
    }

    /// Creates or resizes the swap chain. `overlay` makes it transparent so that the video below shows through.
    pub fn resize(&mut self, w: u32, h: u32, overlay: bool) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if self.swap.is_some() && self.size == (w, h) && self.overlay == overlay { return Ok(()); }
        unsafe {
            self.release_target();
            if let (Some(s), true) = (&self.swap, self.overlay == overlay) {
                s.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, SWAP_FLAGS)?;
            } else {
                self.drop_swap();
                let factory: IDXGIFactory2 = self.dxgi.GetAdapter()?.GetParent()?;
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, AlphaMode: if overlay { DXGI_ALPHA_MODE_PREMULTIPLIED } else { DXGI_ALPHA_MODE_IGNORE }, Flags: SWAP_FLAGS.0 as u32, ..Default::default()
                };
                let s: IDXGISwapChain2 = factory.CreateSwapChainForComposition(&self.dxgi, &desc, None)?.cast()?;
                s.SetMaximumFrameLatency(1)?;
                self.waitable = s.GetFrameLatencyWaitableObject();
                self.attached = false;
                self.swap = Some(s);
            }
            self.size = (w, h);
            self.overlay = overlay;
            let bb: ID3D11Texture2D = self.swap.as_ref().unwrap().GetBuffer(0)?;
            self.dev.CreateRenderTargetView(&bb, None, Some(&mut self.rtv))?;
        }
        Ok(())
    }
    fn release_target(&mut self) {
        unsafe {
            if let Some(d) = &self.d2d { d.SetTarget(None); }
            self.d2d_target = None;
            self.rtv = None;
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx.ClearState();
            self.ctx.Flush();
        }
    }
    fn drop_swap(&mut self) {
        self.swap = None;
        if !self.waitable.is_invalid() { unsafe { let _ = windows::Win32::Foundation::CloseHandle(self.waitable); } self.waitable = HANDLE::default(); }
    }
    /// Direct2D is created on first use, after the first picture is on screen.
    pub fn d2d(&mut self) -> Result<ID2D1DeviceContext> {
        unsafe {
            if self.d2d.is_none() {
                let f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
                let d = f.CreateDevice(&self.dxgi)?;
                let c = d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
                c.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
                c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.d2d_dev = Some(d);
                self.d2d = Some(c);
            }
            let c = self.d2d.clone().unwrap();
            if self.d2d_target.is_none() {
                let surf: IDXGISurface = self.swap.as_ref().unwrap().GetBuffer(0)?;
                let alpha = if self.overlay { D2D1_ALPHA_MODE_PREMULTIPLIED } else { D2D1_ALPHA_MODE_IGNORE };
                let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: alpha }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() };
                self.d2d_target = Some(c.CreateBitmapFromDxgiSurface(&surf, Some(&p))?);
                c.SetTarget(self.d2d_target.as_ref().unwrap());
            }
            Ok(c)
        }
    }

    pub fn clear(&mut self, c: [f32; 4]) {
        self.frame += 1;
        unsafe { if let Some(r) = &self.rtv { self.ctx.ClearRenderTargetView(r, &c); } }
    }
    pub fn present(&mut self, comp: &Comp) -> Result<()> {
        unsafe {
            let Some(s) = &self.swap else { return Ok(()) };
            s.Present(1, DXGI_PRESENT(0)).ok()?;
            // A new swap chain only becomes visible once it has a picture.
            if !self.attached { comp.main.SetContent(s)?; comp.dev.Commit()?; self.attached = true; }
            Ok(())
        }
    }

    /// Colour table for a document (33 x 33 x 33, RGBA16).
    pub fn set_lut(&mut self, doc: u64, t: &[u16]) -> Result<()> {
        unsafe {
            let n = cp_core::color::N as u32;
            let d = D3D11_TEXTURE3D_DESC { Width: n, Height: n, Depth: n, MipLevels: 1, Format: DXGI_FORMAT_R16G16B16A16_UNORM, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
            let i = D3D11_SUBRESOURCE_DATA { pSysMem: t.as_ptr() as _, SysMemPitch: n * 8, SysMemSlicePitch: n * n * 8 };
            let (mut x, mut v) = (None, None);
            self.dev.CreateTexture3D(&d, Some(&i), Some(&mut x))?;
            self.dev.CreateShaderResourceView(&x.unwrap(), None, Some(&mut v))?;
            self.luts.insert(doc, v.unwrap());
            Ok(())
        }
    }
    pub fn drop_luts(&mut self) { self.luts.clear(); }
    pub fn has_lut(&self, doc: u64) -> bool { self.luts.contains_key(&doc) }

    /// Replaces the single big texture used for moving pictures.
    pub fn set_flat(&mut self, px: &[u8], w: u32, h: u32) -> Result<()> {
        assert!(px.len() >= (w * h * 4) as usize);
        unsafe {
            if self.flat.as_ref().is_none_or(|f| (f.2, f.3) != (w, h)) {
                let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 0, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32, ..Default::default() };
                let (mut t, mut v) = (None, None);
                self.dev.CreateTexture2D(&d, None, Some(&mut t))?;
                let t: ID3D11Texture2D = t.unwrap();
                self.dev.CreateShaderResourceView(&t, None, Some(&mut v))?;
                self.flat = Some((t, v.unwrap(), w, h));
            }
            let f = self.flat.as_ref().unwrap();
            self.ctx.UpdateSubresource(&f.0, 0, None, px.as_ptr() as _, w * 4, 0);
            self.ctx.GenerateMips(&f.1);
            Ok(())
        }
    }
    pub fn drop_flat(&mut self) { self.flat = None; }

    // ---- tiles

    pub fn has(&self, doc: u64, k: Key) -> Option<bool> { self.tiles.get(&(doc, k)).map(|s| s.exact) }
    /// The tiles of this document that are here now count as faded in.
    pub fn no_fade(&mut self, doc: u64) { for (k, s) in self.tiles.iter_mut() { if k.0 == doc { s.born = 0.0; } } }
    pub fn count(&self) -> usize { self.tiles.len() }
    pub fn bytes(&self) -> usize { self.arrays.len() * SLICES as usize * TEX * TEX * 4 }

    /// Creates one more array. Called while nothing moves, so that it is there when something does.
    pub fn grow(&mut self) -> Result<bool> {
        if self.arrays.len() >= ARRAYS { return Ok(false); }
        {
            unsafe {
                let d = D3D11_TEXTURE2D_DESC { Width: TEX as u32, Height: TEX as u32, MipLevels: 1, ArraySize: SLICES, Format: DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
                let (mut t, mut v) = (None, None);
                self.dev.CreateTexture2D(&d, None, Some(&mut t))?;
                let t: ID3D11Texture2D = t.unwrap();
                self.dev.CreateShaderResourceView(&t, None, Some(&mut v))?;
                let a = self.arrays.len();
                self.arrays.push((t, v.unwrap()));
                self.free.extend((0..SLICES).rev().map(|s| (a, s)));
            }
        }
        Ok(true)
    }
    pub fn spare(&self) -> usize { self.free.len() }

    fn slot(&mut self) -> Result<(usize, u32)> {
        if let Some(s) = self.free.pop() { return Ok(s); }
        if self.grow()? { return Ok(self.free.pop().unwrap()); }
        // Throw out the longest unused, several at once so this stays rare.
        let mut v: Vec<(u64, (u64, Key))> = self.tiles.iter().map(|(k, s)| (s.used, *k)).collect();
        let n = (v.len() / 16).max(1).min(v.len().saturating_sub(1));
        v.select_nth_unstable(n);
        for (_, k) in &v[..n] { if let Some(s) = self.tiles.remove(k) { self.free.push((s.array, s.slice)); self.evicted.push(*k); } }
        self.free.pop().ok_or_else(windows::core::Error::empty)
    }
    pub fn upload(&mut self, doc: u64, k: Key, px: &[u8], exact: bool, now: f64) -> Result<()> {
        assert_eq!(px.len(), TEX * TEX * 4);
        let old = self.tiles.remove(&(doc, k));
        let (array, slice) = match &old { Some(s) => (s.array, s.slice), None => self.slot()? };
        unsafe { self.ctx.UpdateSubresource(&self.arrays[array].0, slice, None, px.as_ptr() as _, (TEX * 4) as u32, 0); }
        let born = old.map_or(now, |s| s.born);
        self.tiles.insert((doc, k), Slot { array, slice, born, used: self.frame, exact });
        Ok(())
    }
    pub fn forget(&mut self, keep: &dyn Fn(u64) -> bool) {
        let gone: Vec<_> = self.tiles.keys().filter(|k| !keep(k.0)).copied().collect();
        self.luts.retain(|k, _| keep(*k));
        for k in gone { if let Some(s) = self.tiles.remove(&k) { self.free.push((s.array, s.slice)); } }
    }
    /// Gives all graphics memory back (window hidden).
    pub fn release_all(&mut self) {
        self.tiles.clear();
        self.free.clear();
        self.arrays.clear();
        self.inst = None;
        self.luts.clear();
        self.flat = None;
        self.release_target();
        self.drop_swap();
        self.d2d = None;
        self.d2d_dev = None;
        unsafe { self.ctx.ClearState(); self.ctx.Flush(); if let Ok(d) = self.dxgi.cast::<IDXGIDevice3>() { d.Trim(); } }
    }

    /// Draws everything that is loaded of `doc`, coarse levels first. Returns true while a tile is still fading in.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, doc: &Doc, m: &Affine, level: usize, now: f64, fade: bool, back: [[f32; 4]; 2]) -> Result<bool> {
        let vis = visible(doc, m, self.size);
        let mut list: Vec<GpuTile> = vec![];
        let mut fading = false;
        for li in (level..=doc.top()).rev() {
            let l = &doc.levels[li];
            let (x0, y0, x1, y1) = tiles_in(doc, li, vis);
            let mut solid = true;
            let begin = list.len();
            let texel = (l.w as f64 / doc.w as f64) / m.scale();
            for y in y0..y1 { for x in x0..x1 {
                let Some(s) = self.tiles.get_mut(&(doc.id, Key { level: li as u8, x: x as u16, y: y as u16 })) else { solid = false; continue };
                s.used = self.frame;
                let f = if fade { ((now - s.born) / FADE).clamp(0.0, 1.0) } else { 1.0 };
                if f < 1.0 { fading = true; solid = false; }
                if !s.exact { solid = false; }
                let (tw, th) = l.tile_size(x, y);
                let k = (1u64 << li) as f64;
                // The last pixel of a shrunken level can stand for less than 2^n pixels: use the true image edge.
                let (ix0, iy0) = ((x * TILE) as f64 * k, (y * TILE) as f64 * k);
                let (ix1, iy1) = ((ix0 + tw as f64 * k).min(doc.w as f64), (iy0 + th as f64 * k).min(doc.h as f64));
                let mut c = [0f32; 8];
                for (i, (px, py)) in [(ix0, iy0), (ix1, iy0), (ix0, iy1), (ix1, iy1)].into_iter().enumerate() {
                    let p = m.at(px, py);
                    c[i * 2] = p.0 as f32;
                    c[i * 2 + 1] = p.1 as f32;
                }
                let p = PAD as f32;
                list.push(GpuTile { c, uv: [p, p, p + ((ix1 - ix0) / k) as f32, p + ((iy1 - iy0) / k) as f32], array: s.array as u32 | if s.exact { 0 } else { 256 }, slice: s.slice, fade: f as f32, ratio: texel as f32 });
            } }
            // Once a level covers the view completely, nothing below it can be seen.
            if solid { list.drain(..begin); }
        }
        if !list.is_empty() { self.submit(&list, doc.id, doc.alpha, back, false)?; }
        Ok(fading)
    }

    /// Draws the moving picture in the place of the document.
    pub fn draw_flat(&mut self, doc: &Doc, m: &Affine, back: [[f32; 4]; 2]) -> Result<bool> {
        if self.flat.is_none() { return Ok(false); }
        let mut c = [0f32; 8];
        for (i, (x, y)) in [(0, 0), (doc.w, 0), (0, doc.h), (doc.w, doc.h)].into_iter().enumerate() { let p = m.at(x as f64, y as f64); c[i * 2] = p.0 as f32; c[i * 2 + 1] = p.1 as f32; }
        self.submit(&[GpuTile { c, uv: [0.0, 0.0, 1.0, 1.0], array: 0, slice: 0, fade: 1.0, ratio: 1.0 }], doc.id, doc.alpha, back, true)?;
        Ok(true)
    }

    fn submit(&mut self, list: &[GpuTile], id: u64, alpha: bool, back: [[f32; 4]; 2], flat: bool) -> Result<()> {
        unsafe {
            if self.inst.as_ref().is_none_or(|i| i.2 < list.len()) {
                let n = list.len().next_power_of_two().max(256);
                let (mut b, mut v) = (None, None);
                self.dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: (n * size_of::<GpuTile>()) as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32, StructureByteStride: size_of::<GpuTile>() as u32 }, None, Some(&mut b))?;
                let b: ID3D11Buffer = b.unwrap();
                self.dev.CreateShaderResourceView(&b, None, Some(&mut v))?;
                self.inst = Some((b, v.unwrap(), n));
            }
            let (buf, srv, _) = self.inst.as_ref().unwrap();
            let c = &self.ctx;
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            c.Map(buf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut map))?;
            std::ptr::copy_nonoverlapping(list.as_ptr(), map.pData as *mut GpuTile, list.len());
            c.Unmap(buf, 0);
            let fr = Frame { view: [self.size.0 as f32, self.size.1 as f32], flags: alpha as u32 | if self.luts.contains_key(&id) { 2 } else { 0 }, first: 0, back0: back[0], back1: back[1] };
            c.UpdateSubresource(&self.frame_cb, 0, None, &fr as *const _ as _, 0, 0);
            c.OMSetRenderTargets(Some(std::slice::from_ref(&self.rtv)), None);
            c.OMSetBlendState(&self.blend, None, u32::MAX);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: self.size.0 as f32, Height: self.size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.RSSetScissorRects(Some(&[RECT { left: 0, top: 0, right: self.size.0 as i32, bottom: self.size.1 as i32 }]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(if flat { &self.ps_flat } else { &self.ps }, None);
            c.VSSetConstantBuffers(0, Some(&[Some(self.frame_cb.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.frame_cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone()), Some(self.mip.clone())]));
            let mut views = vec![Some(srv.clone())];
            views.extend((0..ARRAYS).map(|i| self.arrays.get(i).map(|a| a.1.clone())));
            views.push(self.luts.get(&id).cloned());
            views.push(self.flat.as_ref().filter(|_| flat).map(|f| f.1.clone()));
            c.VSSetShaderResources(0, Some(&views[..1]));
            c.PSSetShaderResources(0, Some(&views));
            c.RSSetState(&self.raster);
            c.DrawInstanced(4, list.len() as u32, 0, 0);
        }
        Ok(())
    }

    /// Copies the last drawn picture back, for tests.
    pub fn read_back(&self) -> Result<Vec<u8>> {
        unsafe {
            let bb: ID3D11Texture2D = self.swap.as_ref().unwrap().GetBuffer(0)?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            bb.GetDesc(&mut d);
            d.Usage = D3D11_USAGE_STAGING;
            d.BindFlags = 0;
            d.MiscFlags = 0;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut t = None;
            self.dev.CreateTexture2D(&d, None, Some(&mut t))?;
            let t: ID3D11Texture2D = t.unwrap();
            self.ctx.CopyResource(&t, &bb);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut v = Vec::with_capacity((d.Width * d.Height * 4) as usize);
            for y in 0..d.Height { v.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch) as usize), d.Width as usize * 4)); }
            self.ctx.Unmap(&t, 0);
            Ok(v)
        }
    }
}

/// The part of the image (in image pixels) that the window shows.
pub fn visible(doc: &Doc, m: &Affine, size: (u32, u32)) -> [f64; 4] {
    let inv = m.inverse();
    let c = [(0.0, 0.0), (size.0 as f64, 0.0), (0.0, size.1 as f64), (size.0 as f64, size.1 as f64)].map(|p| inv.at(p.0, p.1));
    let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for p in c { a = (a.0.min(p.0), a.1.min(p.1)); b = (b.0.max(p.0), b.1.max(p.1)); }
    [a.0.max(0.0), a.1.max(0.0), b.0.min(doc.w as f64), b.1.min(doc.h as f64)]
}
/// Tile range of a level that covers an image rectangle: x0, y0, x1, y1 (end not included).
pub fn tiles_in(doc: &Doc, level: usize, r: [f64; 4]) -> (usize, usize, usize, usize) {
    let l = &doc.levels[level];
    if r[2] <= r[0] || r[3] <= r[1] { return (0, 0, 0, 0); }
    let s = (TILE as f64) * (1u64 << level) as f64;
    ((r[0] / s) as usize, (r[1] / s) as usize, ((r[2] / s).ceil() as usize).min(l.tx), ((r[3] / s).ceil() as usize).min(l.ty))
}
/// The coarsest level that still has at least one image pixel per screen pixel.
pub fn level_for(doc: &Doc, scale: f64) -> usize { ((1.0 / scale * 1.0001).log2().floor().max(0.0) as usize).min(doc.top()) }
