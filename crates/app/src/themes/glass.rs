//! Icons in circles on a translucent disc. Labels only appear in the center and under the
//! submenu's circles.

use radialdeck_core::Direction;
use radialdeck_core::config::{Color, Content, Item};
use radialdeck_core::interaction::Selection;
use radialdeck_core::layout::{Point, RadialLayout, Rect};
use windows::core::Result;

use super::Scene;
use crate::render::{Canvas, TextStyle};

const CENTER: Point = Point { x: 0.0, y: 0.0 };
const DISC_RADIUS: f32 = 168.0;
const MAIN_RING: f32 = 118.0;
const MAIN_RADIUS: f32 = 28.0;
const MAIN_ICON: f32 = 24.0;
const SUBMENU_RING: f32 = 232.0;
const SUBMENU_RADIUS: f32 = 24.0;
const SUBMENU_ICON: f32 = 20.0;
const MARKER_RING: f32 = 157.0;
const MARKER_RADIUS: f32 = 3.0;

const CHIP_HEIGHT: f32 = 20.0;
const CHIP_PADDING: f32 = 8.0;
/// Neighbouring circles are 104 px apart.
const CHIP_MAX_WIDTH: f32 = 100.0;
const CHIP_GAP: f32 = 5.0;

const DISC: Color = Color::rgb(0x12151B);
const MAIN_FILL: Color = Color::rgb(0x272C36);
const SUBMENU_FILL: Color = Color::rgb(0x1A1E26);
const DARK: Color = Color::rgb(0x0B0E13);
const WHITE: Color = Color::rgb(0xFFFFFF);

const CENTER_LABEL: TextStyle = TextStyle {
    size: 16,
    semibold: true,
    centered: true,
};
const SMALL: TextStyle = TextStyle {
    size: 12,
    semibold: false,
    centered: true,
};

pub fn paint(canvas: &mut Canvas, scene: &Scene) -> Result<()> {
    canvas.disc(CENTER, DISC_RADIUS, DISC.alpha(0.90))?;
    canvas.ring(DISC_RADIUS - 0.5, 1.0, WHITE.alpha(0.14))?;
    for direction in Direction::ALL {
        paint_main(canvas, scene, direction)?;
    }
    if let Some(group) = scene.selection.direction() {
        let items = scene.items(group);
        for (index, item) in items.iter().enumerate() {
            let angle = RadialLayout::item_angle(group, items.len(), index);
            let selected = scene.selection == Selection::Submenu(group, index);
            paint_item(canvas, scene, item, angle, selected)?;
        }
    }
    paint_center(canvas, scene)
}

fn paint_main(canvas: &mut Canvas, scene: &Scene, direction: Direction) -> Result<()> {
    let Some(entry) = scene.menu.get(direction) else {
        return Ok(());
    };
    let center = Point::from_polar(direction.angle(), MAIN_RING);
    let selected = scene.selection.direction() == Some(direction);
    let (fill, icon) = colors(scene, selected, MAIN_FILL);
    canvas.disc(center, MAIN_RADIUS, fill)?;
    canvas.icon(scene.entry_icon(entry), center, MAIN_ICON, icon)?;
    if matches!(entry.content, Content::Group(_)) {
        let marker = Point::from_polar(direction.angle(), MARKER_RING);
        canvas.disc(marker, MARKER_RADIUS, scene.accent)?;
    }
    Ok(())
}

fn paint_item(
    canvas: &mut Canvas,
    scene: &Scene,
    item: &Item,
    angle: f32,
    selected: bool,
) -> Result<()> {
    let center = Point::from_polar(angle, SUBMENU_RING);
    let (fill, icon) = colors(scene, selected, SUBMENU_FILL);
    canvas.disc(center, SUBMENU_RADIUS, fill)?;
    canvas.icon(scene.item_icon(item), center, SUBMENU_ICON, icon)?;

    let width = canvas.text_width(&item.label, SMALL)?.ceil() + 2.0 * CHIP_PADDING;
    let half_width = width.min(CHIP_MAX_WIDTH) / 2.0;
    let top = center.y + SUBMENU_RADIUS + CHIP_GAP;
    let chip = Rect {
        left: center.x - half_width,
        top,
        right: center.x + half_width,
        bottom: top + CHIP_HEIGHT,
    };
    canvas.rounded_rect(chip, CHIP_HEIGHT / 2.0, DISC)?;
    let text = Rect {
        left: chip.left + CHIP_PADDING - 1.0,
        right: chip.right - CHIP_PADDING + 1.0,
        ..chip
    };
    canvas.text(&item.label, SMALL, text, WHITE)
}

/// Fill and icon colors of a circle.
fn colors(scene: &Scene, selected: bool, fill: Color) -> (Color, Color) {
    if selected {
        (scene.accent, scene.accent.best_text(DARK, WHITE))
    } else {
        (fill, WHITE)
    }
}

fn paint_center(canvas: &mut Canvas, scene: &Scene) -> Result<()> {
    let line = |y: f32| Rect {
        left: -76.0,
        top: y - 12.0,
        right: 76.0,
        bottom: y + 12.0,
    };
    let (selected, hint) = scene.center_text();
    match selected {
        Some(selected) => {
            canvas.text(selected, CENTER_LABEL, line(-9.0), WHITE)?;
            canvas.text(hint, SMALL, line(12.0), WHITE.alpha(0.65))
        }
        None => canvas.text(hint, CENTER_LABEL, line(0.0), WHITE.alpha(0.65)),
    }
}
