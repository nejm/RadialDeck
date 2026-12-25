//! Painters. Each theme draws a scene; where things are comes from its layout.

mod cards;
mod glass;
mod segments;

use radialdeck_core::Direction;
use radialdeck_core::config::{Action, Color, Config, Content, Entry, Item, Menu, Theme};
use radialdeck_core::interaction::Selection;
use radialdeck_core::layout::{CardsLayout, RadialLayout, WheelLayout};
use windows::core::Result;

use crate::images::{self, Images};
use crate::render::{Canvas, Icon, icons};

pub fn layout(theme: Theme) -> &'static dyn WheelLayout {
    match theme {
        Theme::Segments => &RadialLayout::SEGMENTS,
        Theme::Glass => &RadialLayout::GLASS,
        Theme::Cards => &CardsLayout,
    }
}

pub fn paint(
    config: &Config,
    selection: Selection,
    images: &Images,
    canvas: &mut Canvas,
) -> Result<()> {
    let scene = Scene {
        menu: &config.menu,
        selection,
        images,
        accent: config.accents.get(config.theme),
    };
    match config.theme {
        Theme::Segments => segments::paint(canvas, &scene),
        Theme::Glass => glass::paint(canvas, &scene),
        Theme::Cards => cards::paint(canvas, &scene),
    }
}

struct Scene<'a> {
    menu: &'a Menu,
    selection: Selection,
    images: &'a Images,
    accent: Color,
}

impl Scene<'_> {
    /// Selected label and hint, for themes that show them in the center.
    fn center_text(&self) -> (Option<&str>, &'static str) {
        const OPEN: &str = "Release to open";
        match self.selection {
            Selection::None => (None, "Cancel"),
            Selection::Main(direction) => match self.menu.get(direction) {
                Some(entry) => match entry.content {
                    Content::Group(_) => (Some(&entry.label), "Keep going"),
                    Content::Action(_) => (Some(&entry.label), OPEN),
                },
                None => (None, "Cancel"),
            },
            Selection::Submenu(group, index) => {
                (self.items(group).get(index).map(|i| i.label.as_str()), OPEN)
            }
        }
    }

    /// Items of a group, empty for anything else.
    fn items(&self, direction: Direction) -> &[Item] {
        match self.menu.get(direction).map(|entry| &entry.content) {
            Some(Content::Group(items)) => items,
            _ => &[],
        }
    }

    fn entry_icon<'s>(&'s self, entry: &'s Entry) -> Icon<'s> {
        let action = match &entry.content {
            Content::Action(action) => Some(action),
            Content::Group(_) => None,
        };
        self.icon(entry.icon.as_deref(), action)
    }

    fn item_icon<'s>(&'s self, item: &'s Item) -> Icon<'s> {
        self.icon(item.icon.as_deref(), Some(&item.action))
    }

    /// The configured icon, or the program's own, or the one for the type of action.
    fn icon<'s>(&'s self, icon: Option<&'s str>, action: Option<&'s Action>) -> Icon<'s> {
        let image = images::key(icon, action).and_then(|key| self.images.get(&*key));
        if let Some(image) = image {
            return Icon::Image(image);
        }
        Icon::BuiltIn(match (icon, action) {
            (Some(name), _) if icons::is_built_in(name) => name,
            (_, Some(action)) => icons::for_action(action),
            (_, None) => "grid",
        })
    }
}
