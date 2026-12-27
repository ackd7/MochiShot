use std::sync::OnceLock;
use windows::{
    core::{s, Interface, Result, PCSTR},
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::{Fxc::D3DCompile, *},
            Direct3D11::*,
            DirectWrite::*,
            Dxgi::{Common::*, *},
            Imaging::*,
        },
        System::Com::*,
        UI::WindowsAndMessaging::GetClientRect,
    },
};

#[derive(Clone, Copy)]
pub enum GlassMode {
    LiquidGlass,
    Frosted,
    Solid,
}

const SOURCE: &str = r#"
Texture2D<float4> bg:register(t0);
float4 vs(uint id:SV_VertexID):SV_Position {
 return float4(id==1?3:-1,id==2?-3:1,0,1);
}
float3 blur(float2 p,float2 size,float stepSize){
 float3 c=0;
 [unroll] for(int y=-2;y<=2;y++)
 [unroll] for(int x=-2;x<=2;x++)
 c+=bg.Load(int3(clamp(p+float2(x,y)*stepSize,0,size-1),0)).rgb;
 return c/25;
}
float4 frost(float4 p:SV_Position):SV_Target {
 uint w,h; bg.GetDimensions(w,h);
 return float4(lerp(blur(p.xy,float2(w,h),2),float3(.93,.96,1),.32),1);
}
float4 liquid(float4 p:SV_Position):SV_Target {
 uint w,h; bg.GetDimensions(w,h);
 float2 size=float2(w,h), q=p.xy/size*2-1;
 float edge=pow(saturate(max(abs(q.x),abs(q.y))),8);
 float2 uv=p.xy-q*edge*min(16,min(w,h)*.15);
 float3 c=blur(uv,size,1);
 return float4(lerp(c,float3(.83,.92,1),.14)+edge*(.16-.09*q.y),1);
}
"#;
unsafe fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let mut blob = None;
    D3DCompile(
        SOURCE.as_ptr().cast(),
        SOURCE.len(),
        None,
        None,
        None,
        entry,
        target,
        0,
        0,
        &mut blob,
        None,
    )?;
    let b = blob.unwrap();
    Ok(std::slice::from_raw_parts(b.GetBufferPointer().cast(), b.GetBufferSize()).to_vec())
}
struct WindowSwapChain {
    key: (isize, u32, u32),
    chain: IDXGISwapChain1,
    buffer: ID3D11Texture2D,
    copy: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    target: ID3D11RenderTargetView,
}
struct Gpu {
    window: Option<WindowSwapChain>,
    dc: ID2D1DeviceContext,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    liquid: ID3D11PixelShader,
    frost: ID3D11PixelShader,
    drawing: bool,
    captured: bool,
}
impl Gpu {
    unsafe fn from_device(device: ID3D11Device, ctx: ID3D11DeviceContext) -> Result<Self> {
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dx: IDXGIDevice = device.cast()?;
        let dc = factory
            .CreateDevice(&dx)?
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        static CACHE: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
        if CACHE.get().is_none() {
            let _ = CACHE.set([
                compile(s!("vs"), s!("vs_4_0"))?,
                compile(s!("liquid"), s!("ps_4_0"))?,
                compile(s!("frost"), s!("ps_4_0"))?,
            ]);
        }
        let [v, l, f] = CACHE.get().unwrap();
        let (mut vs, mut liquid, mut frost) = (None, None, None);
        device.CreateVertexShader(v, None, Some(&mut vs))?;
        device.CreatePixelShader(l, None, Some(&mut liquid))?;
        device.CreatePixelShader(f, None, Some(&mut frost))?;
        Ok(Self {
            window: None,
            dc,
            device,
            ctx,
            vs: vs.unwrap(),
            liquid: liquid.unwrap(),
            frost: frost.unwrap(),
            drawing: false,
            captured: false,
        })
    }
    unsafe fn create(driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let (mut device, mut ctx) = (None, None);
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )?;
        Self::from_device(device.unwrap(), ctx.unwrap())
    }
    unsafe fn init() -> Result<Self> {
        Self::create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| Self::create(D3D_DRIVER_TYPE_WARP))
    }
    unsafe fn end(&mut self) -> Result<()> {
        if !self.drawing {
            return Err(E_UNEXPECTED.into());
        }
        self.drawing = false;
        self.dc.EndDraw(None, None)
    }
    unsafe fn detach(&mut self) {
        if self.drawing {
            let _ = self.end();
        }
        self.dc.SetTarget(None);
        self.ctx.ClearState();
        self.window = None;
        self.ctx.Flush();
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            self.detach();
            if let Ok(d) = self.dc.GetDevice() {
                d.ClearResources(0)
            }
            if let Ok(dx) = self.device.cast::<IDXGIDevice3>() {
                dx.Trim()
            }
        }
    }
}
pub struct LiquidGlassEngine {
    gpu: Option<Gpu>,
    pub write: IDWriteFactory,
    pub wic: IWICImagingFactory,
    _com: crate::Com,
}
impl LiquidGlassEngine {
    pub fn new() -> Result<Self> {
        unsafe {
            let com = crate::Com::new()?;
            Ok(Self {
                gpu: None,
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                _com: com,
            })
        }
    }
    pub fn adopt_d3d11(
        &mut self,
        device: ID3D11Device,
        ctx: ID3D11DeviceContext,
    ) -> Result<()> {
        if self.gpu.is_none() {
            unsafe {
                self.gpu = Some(Gpu::from_device(device, ctx)?);
            }
        }
        Ok(())
    }
    pub fn ensure_window_swap_chain(&mut self, window: isize) -> Result<()> {
        unsafe {
            let hwnd = HWND(window as _);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r)?;
            if r.right <= 0 || r.bottom <= 0 {
                return Err(E_INVALIDARG.into());
            }
            let key = (window, r.right as u32, r.bottom as u32);
            if self.gpu.is_none() {
                self.gpu = Some(Gpu::init()?);
            }
            let g = self.gpu.as_mut().unwrap();
            if g.drawing {
                return Err(E_UNEXPECTED.into());
            }
            if g.window.as_ref().is_some_and(|w| w.key == key) {
                return Ok(());
            }
            g.detach();
            let d = &g.device;
            let factory: IDXGIFactory2 = d.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: key.1,
                Height: key.2,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForHwnd(d, hwnd, &desc, None, None)?;
            chain.cast::<IDXGISwapChain3>()?.SetColorSpace1(
                windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            )?;
            let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
            let mut td = D3D11_TEXTURE2D_DESC::default();
            buffer.GetDesc(&mut td);
            td.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
            td.MiscFlags = 0;
            let (mut copy, mut view, mut target) = (None, None, None);
            d.CreateTexture2D(&td, None, Some(&mut copy))?;
            let copy = copy.unwrap();
            d.CreateShaderResourceView(&copy, None, Some(&mut view))?;
            d.CreateRenderTargetView(&buffer, None, Some(&mut target))?;
            let surface: IDXGISurface = buffer.cast()?;
            let bitmap = g.dc.CreateBitmapFromDxgiSurface(
                &surface,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: desc.Format,
                        alphaMode: D2D1_ALPHA_MODE_IGNORE,
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                }),
            )?;
            g.dc.SetTarget(&bitmap);
            g.window = Some(WindowSwapChain {
                key,
                chain,
                buffer,
                copy,
                view: view.unwrap(),
                target: target.unwrap(),
            });
            Ok(())
        }
    }
    fn active(&mut self) -> Result<&mut Gpu> {
        self.gpu
            .as_mut()
            .filter(|g| g.window.is_some() && g.drawing)
            .ok_or_else(|| E_UNEXPECTED.into())
    }
    pub fn begin_frame(&mut self) -> Result<&ID2D1DeviceContext> {
        unsafe {
            let g = self
                .gpu
                .as_mut()
                .filter(|g| g.window.is_some() && !g.drawing)
                .ok_or(windows::core::Error::from(E_UNEXPECTED))?;
            g.dc.BeginDraw();
            g.drawing = true;
            g.captured = false;
            Ok(&g.dc)
        }
    }
    pub fn capture_backdrop(&mut self) -> Result<()> {
        unsafe {
            let g = self.active()?;
            g.end()?;
            let w = g.window.as_ref().unwrap();
            g.ctx.CopyResource(&w.copy, &w.buffer);
            g.dc.BeginDraw();
            g.drawing = true;
            g.captured = true;
            Ok(())
        }
    }
    pub fn draw_glass_surface(&mut self, mode: GlassMode) -> Result<()> {
        unsafe {
            if matches!(mode, GlassMode::Solid) {
                self.active()?.dc.Clear(Some(&D2D1_COLOR_F {
                    r: 0.93,
                    g: 0.96,
                    b: 1.,
                    a: 1.,
                }));
                return Ok(());
            }
            if !self.active()?.captured {
                self.capture_backdrop()?
            }
            let g = self.active()?;
            g.end()?;
            let w = g.window.as_ref().unwrap();
            let c = &g.ctx;
            c.ClearState();
            c.OMSetRenderTargets(Some(&[Some(w.target.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: w.key.1 as f32,
                Height: w.key.2 as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&g.vs, None);
            c.PSSetShader(
                if matches!(mode, GlassMode::LiquidGlass) {
                    &g.liquid
                } else {
                    &g.frost
                },
                None,
            );
            c.PSSetShaderResources(0, Some(&[Some(w.view.clone())]));
            c.Draw(3, 0);
            c.ClearState();
            g.dc.BeginDraw();
            g.drawing = true;
            Ok(())
        }
    }
    pub fn end_frame(&mut self) -> Result<()> {
        unsafe {
            let g = self.active()?;
            g.end()?;
            g.window
                .as_ref()
                .unwrap()
                .chain
                .Present(1, DXGI_PRESENT(0))
                .ok()
        }
    }
    pub fn suspend_gpu(&mut self) {
        self.gpu = None;
        crate::config::trim_process_memory()
    }
}

#[cfg(test)]
mod lazy_tests {
    use super::*;

    #[test]
    fn defers_device_until_window() {
        let e = LiquidGlassEngine::new().unwrap();
        assert!(e.gpu.is_none());
    }
}
