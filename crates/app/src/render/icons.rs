//! Built-in SVG icons, drawn on a 24 × 24 grid with `currentColor` strokes.

use radialdeck_core::config::Action;

macro_rules! icons {
    ($($name:literal)*) => {
        &[$(($name, include_str!(concat!("../../assets/icons/", $name, ".svg")))),*]
    };
}

/// Names and SVG sources, in alphabetical order.
#[rustfmt::skip]
pub const ICONS: &[(&str, &str)] = icons![
    "app" "archive" "bell" "book" "bookmark" "briefcase" "calculator" "calendar" "camera" "cart"
    "chart" "chat" "clock" "close" "cloud" "code" "coffee" "database" "download" "edit" "file"
    "folder" "game" "globe" "grid" "headphones" "heart" "home" "image" "key" "link" "lock"
    "mail" "mic" "monitor" "moon" "music" "phone" "pin" "play" "power" "printer" "search"
    "settings" "shield" "star" "sun" "terminal" "trash" "upload" "user" "users" "video" "zap"
];

/// The SVG source of an icon. Unknown names get the generic one.
pub fn source(name: &str) -> &'static str {
    ICONS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(include_str!("../../assets/icons/app.svg"), |(_, svg)| svg)
}

pub fn is_built_in(name: &str) -> bool {
    ICONS.iter().any(|(known, _)| *known == name)
}

/// The icon for an action's type.
pub fn for_action(action: &Action) -> &'static str {
    match action {
        Action::Folder(_) => "folder",
        Action::Browser(_) => "globe",
        Action::Program(_) => "app",
        Action::Terminal(_) => "terminal",
    }
}
