//! Drawing primitives. Coordinates are device-independent pixels from the wheel's center.

use std::collections::HashMap;

use radialdeck_core::config::{Color, Ink};
use radialdeck_core::layout::{Point, Rect, Sector};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use super::icons;
use crate::images::Image;

/// First installed family wins. DirectWrite lists Segoe UI Variable by optical size.
const FAMILIES: [PCWSTR; 3] = [
    w!("Segoe UI Variable Text"),
    w!("Segoe UI Variable"),
    w!("Segoe UI"),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextStyle {
    pub size: u16,
    pub semibold: bool,
    /// Centered, or aligned to the left.
    pub centered: bool,
}

#[derive(Clone, Copy)]
pub enum Icon<'a> {
    /// Drawn in the color asked for.
    BuiltIn(&'a str),
    /// Keeps its own colors.
    Image(&'a Image),
}

pub struct Canvas {
    context: ID2D1DeviceContext5,
    factory: ID2D1Factory,
    write: IDWriteFactory,
    family: PCWSTR,
    formats: HashMap<TextStyle, IDWriteTextFormat>,
    icons: HashMap<(&'static str, u32), ID2D1SvgDocument>,
    /// By image id.
    bitmaps: HashMap<usize, ID2D1Bitmap1>,
    origin: Point,
}

impl Canvas {
    pub fn new(context: &ID2D1DeviceContext) -> Result<Self> {
        // SAFETY: COM calls with valid arguments, on the UI thread like every use of a Canvas.
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                context: context.cast()?,
                factory: context.GetFactory()?,
                family: installed_family(&write)?,
                write,
                formats: HashMap::new(),
                icons: HashMap::new(),
                bitmaps: HashMap::new(),
                origin: Point { x: 0.0, y: 0.0 },
            })
        }
    }

    /// Starts a frame whose center is at `origin` in the surface.
    pub(super) fn set_origin(&mut self, origin: Point) {
        self.origin = origin;
        self.reset_transform();
    }

    fn reset_transform(&self) {
        let transform = Matrix3x2::translation(self.origin.x, self.origin.y);
        // SAFETY: valid pointer for the duration of the call.
        unsafe { self.context.SetTransform(&transform) };
    }

    pub fn disc(&self, center: Point, radius: f32, ink: impl Into<Ink>) -> Result<()> {
        let brush = self.brush(ink)?;
        // SAFETY: valid pointer for the duration of the call.
        unsafe { self.context.FillEllipse(&circle(center, radius), &brush) };
        Ok(())
    }

    /// A circle line around the center.
    pub fn ring(&self, radius: f32, width: f32, ink: impl Into<Ink>) -> Result<()> {
        let brush = self.brush(ink)?;
        let circle = circle(Point { x: 0.0, y: 0.0 }, radius);
        // SAFETY: valid pointer for the duration of the call.
        unsafe { self.context.DrawEllipse(&circle, &brush, width, None) };
        Ok(())
    }

    pub fn rounded_rect(&self, area: Rect, radius: f32, ink: impl Into<Ink>) -> Result<()> {
        let brush = self.brush(ink)?;
        let shape = D2D1_ROUNDED_RECT {
            rect: rect(area),
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: valid pointer for the duration of the call.
        unsafe { self.context.FillRoundedRectangle(&shape, &brush) };
        Ok(())
    }

    /// Fills a ring sector whose straight sides are inset by `gap / 2`, so that neighbours are
    /// separated by an even gap.
    pub fn sector(&self, sector: Sector, gap: f32, ink: impl Into<Ink>) -> Result<()> {
        let corner = |side: f32, radius: f32| {
            let inset = (gap / 2.0 / radius).asin().to_degrees();
            let at = Point::from_polar(sector.middle + side * (sector.sweep / 2.0 - inset), radius);
            Vector2 { x: at.x, y: at.y }
        };
        let arc = |to: Vector2, radius: f32, direction| D2D1_ARC_SEGMENT {
            point: to,
            size: D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.0,
            sweepDirection: direction,
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        let (inner, outer) = (sector.inner, sector.outer);
        let brush = self.brush(ink)?;
        // SAFETY: the sink is filled and closed before the geometry is used.
        unsafe {
            let geometry = self.factory.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(corner(-1.0, inner), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(corner(-1.0, outer));
            sink.AddArc(&arc(
                corner(1.0, outer),
                outer,
                D2D1_SWEEP_DIRECTION_CLOCKWISE,
            ));
            sink.AddLine(corner(1.0, inner));
            sink.AddArc(&arc(
                corner(-1.0, inner),
                inner,
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            ));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.context.FillGeometry(&geometry, &brush, None);
        }
        Ok(())
    }

    /// One line, vertically centered, shortened with an ellipsis if it does not fit.
    pub fn text(
        &mut self,
        text: &str,
        style: TextStyle,
        area: Rect,
        ink: impl Into<Ink>,
    ) -> Result<()> {
        let format = self.format(style)?;
        let brush = self.brush(ink)?;
        let text: Vec<u16> = text.encode_utf16().collect();
        let area = rect(area);
        // SAFETY: valid pointers for the duration of the call.
        unsafe {
            self.context.DrawText(
                &text,
                &format,
                &area,
                &brush,
                None,
                0,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }

    /// Width of a line of text.
    pub fn text_width(&mut self, text: &str, style: TextStyle) -> Result<f32> {
        let format = self.format(style)?;
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: valid pointers for the duration of the calls.
        unsafe {
            self.write
                .CreateTextLayout(&text, &format, f32::MAX, f32::MAX)?
                .GetMetrics(&mut metrics)?;
        }
        Ok(metrics.width)
    }

    /// An icon centered on a point.
    pub fn icon(&mut self, icon: Icon, center: Point, size: f32, color: Color) -> Result<()> {
        match icon {
            Icon::BuiltIn(name) => self.svg(name, center, size, color),
            Icon::Image(image) => self.image(image, center, size),
        }
    }

    pub fn forget_images(&mut self) {
        self.bitmaps.clear();
    }

    /// Fits the picture in a square, keeping its proportions.
    fn image(&mut self, image: &Image, center: Point, size: f32) -> Result<()> {
        let bitmap = match self.bitmaps.get(&image.id) {
            Some(bitmap) => bitmap.clone(),
            None => {
                let size = D2D_SIZE_U {
                    width: image.width,
                    height: image.height,
                };
                let properties = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                let pixels = image.pixels.as_ptr().cast();
                // SAFETY: the pixels are height rows of width * 4 bytes, and are copied.
                let bitmap = unsafe {
                    self.context
                        .CreateBitmap(size, Some(pixels), image.width * 4, &properties)?
                };
                self.bitmaps.insert(image.id, bitmap.clone());
                bitmap
            }
        };
        let scale = size / 2.0 / image.width.max(image.height) as f32;
        let (x, y) = (image.width as f32 * scale, image.height as f32 * scale);
        let area = D2D_RECT_F {
            left: center.x - x,
            top: center.y - y,
            right: center.x + x,
            bottom: center.y + y,
        };
        // SAFETY: the bitmap belongs to this device context.
        unsafe {
            self.context.DrawBitmap(
                &bitmap,
                Some(&area),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
        Ok(())
    }

    fn svg(&mut self, name: &str, center: Point, size: f32, color: Color) -> Result<()> {
        let source = icons::source(name);
        let hex = format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b);
        let rgb = u32::from_be_bytes([0, color.r, color.g, color.b]);
        let svg = match self.icons.get(&(source, rgb)) {
            Some(svg) => svg.clone(),
            None => {
                let text = source.replace("currentColor", &hex);
                // SAFETY: the stream copies the bytes.
                let svg = unsafe {
                    let stream = SHCreateMemStream(Some(text.as_bytes()))
                        .ok_or_else(windows::core::Error::from_thread)?;
                    self.context.CreateSvgDocument(
                        &stream,
                        D2D_SIZE_F {
                            width: 24.0,
                            height: 24.0,
                        },
                    )?
                };
                self.icons.insert((source, rgb), svg.clone());
                svg
            }
        };
        let scale = size / 24.0;
        let transform = Matrix3x2 {
            m11: scale,
            m12: 0.0,
            m21: 0.0,
            m22: scale,
            m31: self.origin.x + center.x - size / 2.0,
            m32: self.origin.y + center.y - size / 2.0,
        };
        // SAFETY: valid pointer for the duration of the call.
        unsafe { self.context.SetTransform(&transform) };
        // SAFETY: the document belongs to this device context.
        unsafe { self.context.DrawSvgDocument(&svg) };
        self.reset_transform();
        Ok(())
    }

    fn format(&mut self, style: TextStyle) -> Result<IDWriteTextFormat> {
        if let Some(format) = self.formats.get(&style) {
            return Ok(format.clone());
        }
        // SAFETY: COM calls with valid arguments; the family is a static string.
        let format = unsafe {
            let format = self.write.CreateTextFormat(
                self.family,
                None,
                if style.semibold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                f32::from(style.size),
                &HSTRING::from("en-us"),
            )?;
            format.SetTextAlignment(if style.centered {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            })?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ellipsis = self.write.CreateEllipsisTrimmingSign(&format)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            format.SetTrimming(&trimming, &ellipsis)?;
            format
        };
        self.formats.insert(style, format.clone());
        Ok(format)
    }

    fn brush(&self, ink: impl Into<Ink>) -> Result<ID2D1SolidColorBrush> {
        let Ink { color, alpha } = ink.into();
        let color = D2D1_COLOR_F {
            r: f32::from(color.r) / 255.0,
            g: f32::from(color.g) / 255.0,
            b: f32::from(color.b) / 255.0,
            a: alpha,
        };
        // SAFETY: valid pointer for the duration of the call.
        unsafe { self.context.CreateSolidColorBrush(&color, None) }
    }
}

fn circle(center: Point, radius: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE {
        point: Vector2 {
            x: center.x,
            y: center.y,
        },
        radiusX: radius,
        radiusY: radius,
    }
}

fn rect(area: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: area.left,
        top: area.top,
        right: area.right,
        bottom: area.bottom,
    }
}

fn installed_family(write: &IDWriteFactory) -> Result<PCWSTR> {
    let mut fonts = None;
    // SAFETY: valid out pointers; the names are static strings.
    unsafe {
        write.GetSystemFontCollection(&mut fonts, false)?;
        if let Some(fonts) = fonts {
            for family in FAMILIES {
                let (mut index, mut exists) = (0, BOOL(0));
                fonts.FindFamilyName(family, &mut index, &mut exists)?;
                if exists.as_bool() {
                    return Ok(family);
                }
            }
        }
    }
    Ok(w!("Segoe UI"))
}
