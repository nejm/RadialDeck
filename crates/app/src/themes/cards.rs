//! White cards with labels, and submenus as lists.

use radialdeck_core::Direction;
use radialdeck_core::config::{Color, Content};
use radialdeck_core::interaction::Selection;
use radialdeck_core::layout::{CardsLayout, Point, Rect};
use windows::core::Result;

use super::Scene;
use crate::render::{Canvas, Icon, TextStyle};

const CENTER: Point = Point { x: 0.0, y: 0.0 };
const CARD_RADIUS: f32 = 10.0;
const LIST_RADIUS: f32 = 12.0;
const ROW_RADIUS: f32 = 8.0;
const ICON_SIZE: f32 = 18.0;
const PADDING: f32 = 12.0;

const WHITE: Color = Color::rgb(0xFFFFFF);
const BORDER: Color = Color::rgb(0xAAB3C0);
const TEXT: Color = Color::rgb(0x1A1F28);
const MUTED: Color = Color::rgb(0x5A6473);

const LABEL: TextStyle = TextStyle {
    size: 14,
    semibold: false,
    centered: false,
};
const MARKER: TextStyle = TextStyle {
    size: 18,
    semibold: false,
    centered: true,
};

pub fn paint(canvas: &mut Canvas, scene: &Scene) -> Result<()> {
    paint_center(canvas)?;
    for direction in Direction::ALL {
        paint_card(canvas, scene, direction)?;
    }
    match scene.selection.direction() {
        Some(group) => paint_list(canvas, scene, group),
        None => Ok(()),
    }
}

fn paint_center(canvas: &mut Canvas) -> Result<()> {
    let radius = CardsLayout::CENTER_RADIUS;
    let area = Rect {
        left: -radius,
        top: -radius,
        right: radius,
        bottom: radius,
    };
    panel(canvas, area, radius, WHITE, BORDER)?;
    canvas.icon(Icon::BuiltIn("close"), CENTER, 16.0, MUTED)
}

fn paint_card(canvas: &mut Canvas, scene: &Scene, direction: Direction) -> Result<()> {
    let Some(entry) = scene.menu.get(direction) else {
        return Ok(());
    };
    let area = CardsLayout::card(direction);
    let selected = scene.selection.direction() == Some(direction);
    let (fill, border, text) = if selected {
        (scene.accent, scene.accent, selected_text(scene))
    } else {
        (WHITE, BORDER, TEXT)
    };
    panel(canvas, area, CARD_RADIUS, fill, border)?;

    let mut content = area;
    if matches!(entry.content, Content::Group(_)) {
        let marker = Rect {
            left: area.right - 24.0,
            // The glyph sits low in its line.
            top: area.top - 2.0,
            bottom: area.bottom - 2.0,
            right: area.right - 6.0,
        };
        canvas.text("›", MARKER, marker, text)?;
        content.right = marker.left + PADDING - 2.0;
    }
    line(canvas, scene.entry_icon(entry), &entry.label, content, text)
}

fn paint_list(canvas: &mut Canvas, scene: &Scene, group: Direction) -> Result<()> {
    let items = scene.items(group);
    if items.is_empty() {
        return Ok(());
    }
    let list = CardsLayout::list(group, items.len());
    panel(canvas, list, LIST_RADIUS, WHITE, BORDER)?;
    for (index, item) in items.iter().enumerate() {
        let row = CardsLayout::row(group, items.len(), index);
        let text = if scene.selection == Selection::Submenu(group, index) {
            canvas.rounded_rect(row, ROW_RADIUS, scene.accent)?;
            selected_text(scene)
        } else {
            TEXT
        };
        line(canvas, scene.item_icon(item), &item.label, row, text)?;
    }
    Ok(())
}

fn selected_text(scene: &Scene) -> Color {
    scene.accent.best_text(TEXT, WHITE)
}

/// An icon, then a label.
fn line(canvas: &mut Canvas, icon: Icon, label: &str, area: Rect, color: Color) -> Result<()> {
    let center = Point {
        x: area.left + PADDING + ICON_SIZE / 2.0,
        y: f32::midpoint(area.top, area.bottom),
    };
    canvas.icon(icon, center, ICON_SIZE, color)?;
    let text = Rect {
        left: area.left + PADDING + ICON_SIZE + 8.0,
        right: area.right - PADDING,
        ..area
    };
    canvas.text(label, LABEL, text, color)
}

/// A bordered shape with a soft shadow, made of a few faint layers.
fn panel(canvas: &Canvas, area: Rect, radius: f32, fill: Color, border: Color) -> Result<()> {
    for spread in [5.0, 3.5, 2.0, 0.5] {
        let shadow = Rect {
            left: area.left - spread,
            top: area.top - spread + 2.0,
            right: area.right + spread,
            bottom: area.bottom + spread + 2.0,
        };
        canvas.rounded_rect(shadow, radius + spread, Color::rgb(0).alpha(0.05))?;
    }
    canvas.rounded_rect(area, radius, border)?;
    let inside = Rect {
        left: area.left + 1.0,
        top: area.top + 1.0,
        right: area.right - 1.0,
        bottom: area.bottom - 1.0,
    };
    canvas.rounded_rect(inside, radius - 1.0, fill)
}
