//! The wheel on screen: placement, drawing and selection. The window is created once, kept
//! hidden and never focused.

use std::time::Instant;

use radialdeck_core::Direction;
use radialdeck_core::config::Config;
use radialdeck_core::interaction::{Selection, Target, Wheel};
use radialdeck_core::layout::{MenuShape, Point, Rect, WheelLayout};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Result};

use crate::images::Images;
use crate::input::hooks;
use crate::render::{Canvas, Renderer, Surface};
use crate::{Options, log, themes};

pub struct Overlay {
    hwnd: HWND,
    renderer: Option<Renderer>,
    options: Options,
    images: Images,
    open: Option<OpenWheel>,
}

struct OpenWheel {
    /// On screen, in physical pixels.
    center: (i32, i32),
    surface: Surface,
    wheel: Wheel<&'static dyn WheelLayout>,
}

impl OpenWheel {
    fn to_wheel(&self, at: (i32, i32)) -> Point {
        Point {
            x: (at.0 - self.center.0) as f32 / self.surface.scale,
            y: (at.1 - self.center.1) as f32 / self.surface.scale,
        }
    }
}

impl Overlay {
    pub fn new(hwnd: HWND, options: Options, config: &Config) -> Result<Self> {
        let mut overlay = Self {
            hwnd,
            renderer: None,
            options,
            images: Images::new(),
            open: None,
        };
        overlay.prepare(config)?;
        Ok(overlay)
    }

    /// Replaces the icons that come from files.
    pub fn set_images(&mut self, images: Images, config: &Config) -> Result<()> {
        self.images = images;
        if let Some(renderer) = &mut self.renderer {
            renderer.forget_images();
        }
        match &self.open {
            Some(open) => {
                let (surface, selection) = (open.surface, open.wheel.selection());
                self.draw(config, surface, selection)
            }
            None => self.prepare(config),
        }
    }

    /// Draws every state once while hidden: shaders, glyphs and icons are otherwise loaded on
    /// the first open.
    pub fn prepare(&mut self, config: &Config) -> Result<()> {
        let (_, scale) = monitor_at(hooks::cursor())?;
        let surface = surface(
            themes::layout(config.theme).bounds(&MenuShape::from(&config.menu)),
            scale,
        );
        self.draw(config, surface, Selection::None)?;
        for direction in Direction::ALL {
            self.draw(config, surface, Selection::Main(direction))?;
        }
        if let Some(renderer) = &self.renderer {
            renderer.hide()?;
        }
        Ok(())
    }

    pub fn open(&mut self, config: &Config, at: (i32, i32)) -> Result<()> {
        let started = Instant::now();
        let (screen, scale) = monitor_at(at)?;
        let menu = MenuShape::from(&config.menu);
        let layout = themes::layout(config.theme);
        let bounds = layout.bounds(&menu);
        let Placement {
            surface,
            corner,
            center,
        } = place(at, screen, scale, bounds);
        let (width, height) = (surface.width as i32, surface.height as i32);
        let shift = (center.0 - at.0, center.1 - at.1);
        // Keep any movement made since the press.
        let shifted = || {
            let now = hooks::pointer();
            (now.0 + shift.0, now.1 + shift.1)
        };

        let mut open = OpenWheel {
            center,
            surface,
            wheel: Wheel::new(layout, menu),
        };
        open.wheel.pointer_moved(open.to_wheel(shifted()));
        self.draw(config, surface, open.wheel.selection())?;
        // SAFETY: our own window; SWP_NOACTIVATE keeps the focus where it is.
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                corner.0,
                corner.1,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )?;
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        if shift != (0, 0) {
            // After drawing, so it cannot race with the very move that opened the wheel.
            let to = shifted();
            // SAFETY: no pointers involved.
            if unsafe { SetCursorPos(to.0, to.1) }.is_ok() {
                hooks::set_pointer(to);
            }
        }
        self.open = Some(open);
        if let Some(renderer) = &self.renderer {
            renderer.show(animations_enabled())?;
        }
        if self.options.diagnostics {
            log::write(&format!("diag: opened in {:?}", started.elapsed()));
        }
        Ok(())
    }

    pub fn pointer_moved(&mut self, config: &Config) -> Result<()> {
        let Some(open) = &mut self.open else {
            return Ok(());
        };
        let at = open.to_wheel(hooks::pointer());
        if open.wheel.pointer_moved(at) {
            let (surface, selection) = (open.surface, open.wheel.selection());
            self.draw(config, surface, selection)?;
        }
        Ok(())
    }

    /// Closes, and tells what was selected at the release point.
    pub fn commit(&mut self, at: (i32, i32)) -> Option<Target> {
        let open = self.take_open()?;
        let at = open.to_wheel(at);
        open.wheel.commit(at)
    }

    /// Closes without selecting anything. Returns whether it was open.
    pub fn close(&mut self) -> bool {
        self.take_open().is_some()
    }

    fn take_open(&mut self) -> Option<OpenWheel> {
        let open = self.open.take()?;
        // SAFETY: our own window.
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        if let Some(renderer) = &self.renderer
            && let Err(error) = renderer.hide()
        {
            log::write(&format!("error: hide failed: {error}"));
        }
        Some(open)
    }

    /// Draws, rebuilding the device once if it was lost (sleep, driver update, GPU change).
    fn draw(&mut self, config: &Config, surface: Surface, selection: Selection) -> Result<()> {
        let started = Instant::now();
        let images = &self.images;
        let paint = |canvas: &mut Canvas| themes::paint(config, selection, images, canvas);
        if let Some(renderer) = &mut self.renderer {
            match renderer.draw(surface, paint) {
                Ok(()) => {
                    if self.options.diagnostics {
                        log::write(&format!("diag: drawn in {:?}", started.elapsed()));
                    }
                    return Ok(());
                }
                Err(error) => log::write(&format!("graphics device rebuilt after: {error}")),
            }
        }
        // The old target must be gone before the window can take a new one.
        self.renderer = None;
        let mut renderer = Renderer::new(self.hwnd, surface, self.options.warp)?;
        renderer.draw(surface, paint)?;
        if self.open.is_some() {
            renderer.show(false)?;
        }
        self.renderer = Some(renderer);
        Ok(())
    }
}

struct Placement {
    surface: Surface,
    /// Top left of the window, on screen.
    corner: (i32, i32),
    /// Center of the wheel, on screen.
    center: (i32, i32),
}

/// Centers the wheel on a point, moved as needed to stay inside its screen.
fn place(at: (i32, i32), screen: (i32, i32, i32, i32), scale: f32, bounds: Rect) -> Placement {
    // Long lists can be taller than a small screen: shrink rather than cut. The surface is up
    // to four pixels larger than the bounds.
    let room = ((screen.2 - screen.0) as f32, (screen.3 - screen.1) as f32);
    let scale = scale
        .min((room.0 - 4.0) / (bounds.right - bounds.left))
        .min((room.1 - 4.0) / (bounds.bottom - bounds.top));
    let surface = surface(bounds, scale);
    let (width, height) = (surface.width as i32, surface.height as i32);
    let corner = (
        fit(at.0 - surface.center.0, screen.0, screen.2 - width),
        fit(at.1 - surface.center.1, screen.1, screen.3 - height),
    );
    Placement {
        surface,
        corner,
        center: (corner.0 + surface.center.0, corner.1 + surface.center.1),
    }
}

/// The surface that holds these bounds, with a pixel to spare for antialiasing.
fn surface(bounds: Rect, scale: f32) -> Surface {
    let pixels = |length: f32| (length * scale).ceil() as i32 + 1;
    let center = (pixels(-bounds.left), pixels(-bounds.top));
    Surface {
        width: (center.0 + pixels(bounds.right)) as u32,
        height: (center.1 + pixels(bounds.bottom)) as u32,
        center,
        scale,
    }
}

fn fit(value: i32, min: i32, max: i32) -> i32 {
    if min > max {
        i32::midpoint(min, max)
    } else {
        value.clamp(min, max)
    }
}

/// Bounds (left, top, right, bottom) in physical pixels and scale of the monitor at a point.
fn monitor_at(at: (i32, i32)) -> Result<((i32, i32, i32, i32), f32)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: valid out pointers, and cbSize is set.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok()?;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
    }
    let r = info.rcMonitor;
    Ok(((r.left, r.top, r.right, r.bottom), dpi as f32 / 96.0))
}

fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    enabled.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;
    use radialdeck_core::config::Theme;
    use radialdeck_core::layout::Slot;

    /// Every theme with full groups, on screens of different sizes, scalings and positions.
    #[test]
    fn always_inside_its_own_screen() {
        let menu = MenuShape::new([Slot::Group(8); 8]);
        let screens = [
            ((0, 0, 2880, 1800), 1.75),
            ((-1920, 200, 0, 1280), 1.0),
            ((2880, -400, 6720, 1760), 1.5),
            ((0, -1440, 2560, 0), 1.25),
            ((0, 0, 1366, 768), 1.0),
            ((0, 0, 1280, 720), 1.5),
        ];
        for theme in Theme::ALL {
            let bounds = themes::layout(theme).bounds(&menu);
            for (screen, scale) in screens {
                let (left, top, right, bottom) = screen;
                let middle = (i32::midpoint(left, right), i32::midpoint(top, bottom));
                for at in [
                    (left, top),
                    (right - 1, top),
                    (left, bottom - 1),
                    (right - 1, bottom - 1),
                    middle,
                ] {
                    let Placement {
                        surface,
                        corner,
                        center,
                    } = place(at, screen, scale, bounds);
                    let end = (
                        corner.0 + surface.width as i32,
                        corner.1 + surface.height as i32,
                    );
                    let case = format!("{} at {at:?} on {screen:?}", theme.name());
                    assert!(corner.0 >= left && corner.1 >= top, "{case}");
                    assert!(end.0 <= right && end.1 <= bottom, "{case}");
                    assert!(surface.scale <= scale && surface.scale > 0.0, "{case}");
                    // The whole wheel is drawn, not only its center.
                    let far = |length: f32| (length * surface.scale) as i32;
                    assert!(center.0 + far(bounds.left) >= corner.0, "{case}");
                    assert!(center.1 + far(bounds.bottom) <= end.1, "{case}");
                }
            }
        }
    }

    #[test]
    fn keeps_the_size_and_the_point_when_there_is_room() {
        let bounds = themes::layout(Theme::Segments).bounds(&MenuShape::new([Slot::Group(8); 8]));
        for (screen, scale, at) in [
            ((0, 0, 2880, 1800), 1.75, (1440, 900)),
            ((-1920, 0, 0, 1080), 1.0, (-960, 540)),
        ] {
            let placement = place(at, screen, scale, bounds);
            assert_eq!(placement.surface.scale, scale);
            assert_eq!(placement.center, at);
        }
    }
}
