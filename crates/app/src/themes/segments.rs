//! Solid ring wedges around a dark disc.

use radialdeck_core::Direction;
use radialdeck_core::config::{Color, Content};
use radialdeck_core::interaction::Selection;
use radialdeck_core::layout::{Point, RadialLayout, Rect, Sector};
use windows::core::Result;

use super::Scene;
use crate::render::{Canvas, TextStyle};

const DISC_RADIUS: f32 = 64.0;
const MAIN: (f32, f32) = (72.0, 170.0);
const SUBMENU: (f32, f32) = (176.0, 252.0);
const GAP: f32 = 4.0;
const MARKER: f32 = 5.0;

const DISC: Color = Color::rgb(0x15171A);
const MAIN_FILL: Color = Color::rgb(0x202327);
const SUBMENU_FILL: Color = Color::rgb(0x30343A);
const TEXT: Color = Color::rgb(0xF1F2F4);
const DIM_TEXT: Color = Color::rgb(0xA4A9B1);
const DARK_TEXT: Color = Color::rgb(0x15171A);
const WHITE: Color = Color::rgb(0xFFFFFF);

const MAIN_LABEL: TextStyle = semibold(14);
const SUBMENU_LABEL: TextStyle = semibold(15);
const CENTER_LABEL: TextStyle = semibold(15);
const HINT: TextStyle = TextStyle {
    size: 12,
    semibold: false,
    centered: true,
};

const fn semibold(size: u16) -> TextStyle {
    TextStyle {
        size,
        semibold: true,
        centered: true,
    }
}

pub fn paint(canvas: &mut Canvas, scene: &Scene) -> Result<()> {
    for direction in Direction::ALL {
        paint_main(canvas, scene, direction)?;
    }
    if let Some(group) = scene.selection.direction() {
        paint_submenu(canvas, scene, group)?;
    }
    paint_center(canvas, scene)
}

fn paint_main(canvas: &mut Canvas, scene: &Scene, direction: Direction) -> Result<()> {
    let sector = Sector {
        middle: direction.angle(),
        sweep: 45.0,
        inner: MAIN.0,
        outer: MAIN.1,
    };
    let selected = scene.selection.direction() == Some(direction);
    let (fill, text) = if selected {
        (scene.accent, scene.accent.best_text(DARK_TEXT, WHITE))
    } else {
        (MAIN_FILL, TEXT)
    };
    canvas.sector(sector, GAP, fill)?;

    let Some(entry) = scene.menu.get(direction) else {
        return Ok(());
    };
    if matches!(entry.content, Content::Group(_)) {
        let band = Sector {
            inner: MAIN.1 - MARKER,
            ..sector
        };
        canvas.sector(band, GAP, scene.accent)?;
    }

    let center = Point::from_polar(sector.middle, (MAIN.0 + MAIN.1) / 2.0);
    let icon = Point {
        y: center.y - 11.0,
        ..center
    };
    canvas.icon(scene.entry_icon(entry), icon, 24.0, text)?;
    let line = Point {
        y: center.y + 14.0,
        ..center
    };
    label(canvas, &entry.label, MAIN_LABEL, sector, line, text)
}

fn paint_submenu(canvas: &mut Canvas, scene: &Scene, group: Direction) -> Result<()> {
    let items = scene.items(group);
    for (index, item) in items.iter().enumerate() {
        let sector = Sector {
            middle: RadialLayout::item_angle(group, items.len(), index),
            sweep: RadialLayout::ITEM_DEGREES,
            inner: SUBMENU.0,
            outer: SUBMENU.1,
        };
        let (fill, text) = if scene.selection == Selection::Submenu(group, index) {
            (WHITE, DARK_TEXT)
        } else {
            (SUBMENU_FILL, TEXT)
        };
        canvas.sector(sector, GAP, fill)?;
        let center = Point::from_polar(sector.middle, (SUBMENU.0 + SUBMENU.1) / 2.0);
        label(canvas, &item.label, SUBMENU_LABEL, sector, center, text)?;
    }
    Ok(())
}

fn paint_center(canvas: &mut Canvas, scene: &Scene) -> Result<()> {
    canvas.disc(Point { x: 0.0, y: 0.0 }, DISC_RADIUS, DISC)?;
    let area = |half_width: f32, y: f32| Rect {
        left: -half_width,
        top: y - 12.0,
        right: half_width,
        bottom: y + 12.0,
    };
    let (selected, hint) = scene.center_text();
    match selected {
        Some(selected) => {
            canvas.text(selected, CENTER_LABEL, area(54.0, -9.0), TEXT)?;
            canvas.text(hint, HINT, area(54.0, 12.0), DIM_TEXT)
        }
        None => canvas.text(hint, CENTER_LABEL, area(54.0, 0.0), DIM_TEXT),
    }
}

/// Text on a horizontal line of a wedge, as wide as the wedge allows there.
fn label(
    canvas: &mut Canvas,
    text: &str,
    style: TextStyle,
    sector: Sector,
    center: Point,
    color: Color,
) -> Result<()> {
    let half_height = f32::from(style.size) / 2.0;
    let half_width = sector.half_width_at(center, half_height) - GAP / 2.0 - 3.0;
    let area = Rect {
        left: center.x - half_width,
        top: center.y - 12.0,
        right: center.x + half_width,
        bottom: center.y + 12.0,
    };
    canvas.text(text, style, area, color)
}
