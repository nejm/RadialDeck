//! Built-in SVG icons, drawn on a 24 × 24 grid with `currentColor` strokes.

use radialdeck_core::config::Action;

const ICONS: [(&str, &str); 9] = [
    ("app", include_str!("../../assets/icons/app.svg")),
    ("close", include_str!("../../assets/icons/close.svg")),
    ("download", include_str!("../../assets/icons/download.svg")),
    ("folder", include_str!("../../assets/icons/folder.svg")),
    ("globe", include_str!("../../assets/icons/globe.svg")),
    ("grid", include_str!("../../assets/icons/grid.svg")),
    ("star", include_str!("../../assets/icons/star.svg")),
    ("terminal", include_str!("../../assets/icons/terminal.svg")),
    ("user", include_str!("../../assets/icons/user.svg")),
];

/// The SVG source of an icon. Unknown names get the generic one.
pub fn source(name: &str) -> &'static str {
    ICONS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(ICONS[0].1, |(_, svg)| svg)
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
