//! Direct2D into a premultiplied composition swap chain, shown through DirectComposition.

mod canvas;
pub mod icons;

pub use canvas::{Canvas, Icon, TextStyle};

use radialdeck_core::layout::Point;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};

pub const FADE_SECONDS: f64 = 0.12;

/// Size of the overlay in physical pixels, and where the wheel's center is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub center: (i32, i32),
    /// Physical pixels per device-independent pixel.
    pub scale: f32,
}

pub struct Renderer {
    context: ID2D1DeviceContext,
    dxgi: IDXGIDevice3,
    swap_chain: IDXGISwapChain1,
    size: (u32, u32),
    composition: IDCompositionDevice,
    effect: IDCompositionEffectGroup,
    canvas: Canvas,
    // Kept alive for as long as the window shows our visual.
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

impl Renderer {
    pub fn new(hwnd: HWND, surface: Surface, warp: bool) -> Result<Self> {
        let d3d = if warp {
            create_d3d(D3D_DRIVER_TYPE_WARP)?
        } else {
            create_d3d(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create_d3d(D3D_DRIVER_TYPE_WARP))?
        };
        // SAFETY: COM calls on interfaces owned here, all on the UI thread, with valid
        // descriptors that outlive each call.
        unsafe {
            let dxgi: IDXGIDevice3 = d3d.cast()?;
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let context: ID2D1DeviceContext = factory
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: surface.width,
                Height: surface.height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let dxgi_factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let swap_chain = dxgi_factory.CreateSwapChainForComposition(&d3d, &desc, None)?;

            let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = composition.CreateTargetForHwnd(hwnd, true)?;
            let visual = composition.CreateVisual()?;
            let effect = composition.CreateEffectGroup()?;
            effect.SetOpacity2(0.0)?;
            visual.SetContent(&swap_chain)?;
            visual.SetEffect(&effect)?;
            target.SetRoot(&visual)?;
            composition.Commit()?;

            let canvas = Canvas::new(&context)?;
            Ok(Self {
                context,
                dxgi,
                swap_chain,
                size: (surface.width, surface.height),
                composition,
                effect,
                canvas,
                _target: target,
                _visual: visual,
            })
        }
    }

    pub fn forget_images(&mut self) {
        self.canvas.forget_images();
    }

    /// Draws one frame and presents it.
    pub fn draw(
        &mut self,
        surface: Surface,
        paint: impl FnOnce(&mut Canvas) -> Result<()>,
    ) -> Result<()> {
        let dpi = 96.0 * surface.scale;
        let size = (surface.width, surface.height);
        // SAFETY: as in `new`. The target bitmap is released before the buffers are resized,
        // which ResizeBuffers requires.
        unsafe {
            if size != self.size {
                self.swap_chain.ResizeBuffers(
                    0,
                    size.0,
                    size.1,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                self.size = size;
            }
            let buffer: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let properties = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bitmap = self
                .context
                .CreateBitmapFromDxgiSurface(&buffer, Some(&properties))?;
            self.context.SetTarget(&bitmap);
            self.context.SetDpi(dpi, dpi);
            self.canvas.set_origin(Point {
                x: surface.center.0 as f32 / surface.scale,
                y: surface.center.1 as f32 / surface.scale,
            });

            self.context.BeginDraw();
            self.context.Clear(None);
            let painted = paint(&mut self.canvas);
            let drawn = self.context.EndDraw(None, None);
            self.context.SetTarget(None);
            painted?;
            drawn?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    pub fn show(&self, animate: bool) -> Result<()> {
        // SAFETY: COM calls on interfaces owned by self.
        unsafe {
            if animate {
                let fade = self.composition.CreateAnimation()?;
                fade.AddCubic(0.0, 0.0, (1.0 / FADE_SECONDS) as f32, 0.0, 0.0)?;
                fade.End(FADE_SECONDS, 1.0)?;
                self.effect.SetOpacity(&fade)?;
            } else {
                self.effect.SetOpacity2(1.0)?;
            }
            self.composition.Commit()
        }
    }

    /// Resets the opacity, so the next open cannot flash the old frame.
    pub fn hide(&self) -> Result<()> {
        // SAFETY: COM calls on interfaces owned by self. Trim only drops driver caches.
        unsafe {
            self.effect.SetOpacity2(0.0)?;
            self.composition.Commit()?;
            self.dxgi.Trim();
        }
        Ok(())
    }
}

fn create_d3d(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    // SAFETY: valid out pointer. The device is only ever used from the UI thread.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT
                | D3D11_CREATE_DEVICE_SINGLETHREADED
                | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(windows::core::Error::empty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use radialdeck_core::config::Color;

    /// Direct2D reads less SVG than browsers do, and one bad icon would stop the whole wheel.
    #[test]
    fn every_icon_is_drawn() {
        const SIZE: u32 = 48;
        // SAFETY: COM calls with valid arguments, all on this thread. The mapped rows are read
        // before Unmap.
        unsafe {
            let dxgi: IDXGIDevice3 = create_d3d(D3D_DRIVER_TYPE_WARP).unwrap().cast().unwrap();
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let device = factory.CreateDevice(&dxgi).unwrap();
            let context = device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .unwrap();
            let bitmap = |options| {
                let properties = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: options,
                    ..Default::default()
                };
                let size = D2D_SIZE_U {
                    width: SIZE,
                    height: SIZE,
                };
                context.CreateBitmap(size, None, 0, &properties).unwrap()
            };
            let target = bitmap(D2D1_BITMAP_OPTIONS_TARGET);
            let copy = bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
            context.SetTarget(&target);
            let mut canvas = Canvas::new(&context).unwrap();
            let middle = SIZE as f32 / 2.0;
            for (name, _) in icons::ICONS {
                context.BeginDraw();
                context.Clear(None);
                canvas.set_origin(Point {
                    x: middle,
                    y: middle,
                });
                let center = Point { x: 0.0, y: 0.0 };
                canvas
                    .icon(
                        Icon::BuiltIn(name),
                        center,
                        SIZE as f32,
                        Color::rgb(0xFFFFFF),
                    )
                    .unwrap();
                context.EndDraw(None, None).unwrap();
                copy.CopyFromBitmap(None, &target, None).unwrap();
                let map = copy.Map(D2D1_MAP_OPTIONS_READ).unwrap();
                let visible = (0..SIZE * SIZE)
                    .filter(|i| {
                        *map.bits
                            .add((i / SIZE * map.pitch + i % SIZE * 4 + 3) as usize)
                            > 128
                    })
                    .count();
                copy.Unmap().unwrap();
                assert!(visible > 100, "{name}: {visible} pixels");
            }
        }
    }
}
