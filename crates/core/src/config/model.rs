use serde::Deserialize;

use super::Chord;
use crate::Direction;

pub const VERSION: u32 = 1;
pub const MAX_GROUP_ITEMS: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub theme: Theme,
    pub start_with_windows: bool,
    pub triggers: Triggers,
    pub accents: Accents,
    pub menu: Menu,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Segments,
    Glass,
    Cards,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::Segments, Self::Glass, Self::Cards];

    pub fn name(self) -> &'static str {
        ["Segments", "Glass", "Cards"][self as usize]
    }

    /// The value used in the config file.
    pub fn key(self) -> &'static str {
        ["segments", "glass", "cards"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Triggers {
    pub keyboard: KeyboardTrigger,
    pub mouse: MouseTrigger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardTrigger {
    pub enabled: bool,
    pub chord: Chord,
}

impl Default for KeyboardTrigger {
    fn default() -> Self {
        Self {
            enabled: true,
            chord: Chord::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct MouseTrigger {
    pub enabled: bool,
    pub button: SideButton,
    pub hold_ms: u32,
    pub move_px: u32,
}

impl Default for MouseTrigger {
    fn default() -> Self {
        Self {
            enabled: true,
            button: SideButton::XButton2,
            hold_ms: 180,
            move_px: 12,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum SideButton {
    /// Back
    XButton1,
    /// Forward
    XButton2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const fn rgb(value: u32) -> Self {
        Self {
            r: (value >> 16) as u8,
            g: (value >> 8) as u8,
            b: value as u8,
        }
    }

    pub const fn alpha(self, alpha: f32) -> Ink {
        Ink { color: self, alpha }
    }

    /// Whichever of two text colors has the better contrast on this background.
    pub fn best_text(self, dark: Self, light: Self) -> Self {
        if self.contrast(dark) >= self.contrast(light) {
            dark
        } else {
            light
        }
    }

    /// WCAG contrast ratio, from 1 to 21.
    fn contrast(self, other: Self) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn luminance(self) -> f32 {
        let linear = |channel: u8| {
            let c = f32::from(channel) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }
}

/// A color with an opacity, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub color: Color,
    pub alpha: f32,
}

impl From<Color> for Ink {
    fn from(color: Color) -> Self {
        color.alpha(1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accents {
    pub segments: Color,
    pub glass: Color,
    pub cards: Color,
}

impl Accents {
    pub fn get(&self, theme: Theme) -> Color {
        match theme {
            Theme::Segments => self.segments,
            Theme::Glass => self.glass,
            Theme::Cards => self.cards,
        }
    }
}

impl Default for Accents {
    fn default() -> Self {
        Self {
            segments: Color::rgb(0xFFB224),
            glass: Color::rgb(0x4C9BFF),
            cards: Color::rgb(0x1F4FD8),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Menu {
    pub(super) entries: [Option<Entry>; 8],
}

impl Menu {
    pub fn get(&self, direction: Direction) -> Option<&Entry> {
        self.entries[direction.index()].as_ref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub label: String,
    pub icon: Option<String>,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Action(Action),
    /// At most [`MAX_GROUP_ITEMS`] items.
    Group(Vec<Item>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub label: String,
    pub icon: Option<String>,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Action {
    Folder(FolderAction),
    Browser(BrowserAction),
    Program(ProgramAction),
    Terminal(TerminalAction),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderAction {
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserAction {
    pub browser: Browser,
    /// Folder name of the profile, not its display name.
    #[serde(default = "default_profile")]
    pub profile: String,
    pub url: Option<String>,
    pub exe: Option<String>,
}

fn default_profile() -> String {
    "Default".into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Browser {
    Brave,
    Chrome,
    Edge,
}

impl Browser {
    pub const ALL: [Self; 3] = [Self::Brave, Self::Chrome, Self::Edge];

    pub fn name(self) -> &'static str {
        ["Brave", "Chrome", "Edge"][self as usize]
    }

    /// The value used in the config file.
    pub fn key(self) -> &'static str {
        ["brave", "chrome", "edge"][self as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProgramAction {
    pub path: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub working_directory: Option<String>,
    if_running: Option<IfRunning>,
}

impl ProgramAction {
    /// Focuses by default, or starts a new instance when there are arguments.
    pub fn if_running(&self) -> IfRunning {
        self.if_running.unwrap_or(if self.args.is_empty() {
            IfRunning::Focus
        } else {
            IfRunning::New
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IfRunning {
    Focus,
    New,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalAction {
    pub path: String,
    pub command: Option<String>,
    pub shell: Option<Shell>,
}

impl TerminalAction {
    pub fn shell(&self) -> Shell {
        self.shell.unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shell {
    Pwsh,
    #[default]
    Powershell,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_contrast() {
        let (dark, light) = (Color::rgb(0x15171A), Color::rgb(0xFFFFFF));
        let accents = Accents::default();
        assert_eq!(accents.segments.best_text(dark, light), dark);
        assert_eq!(accents.cards.best_text(dark, light), light);
        assert_eq!(light.best_text(dark, light), dark);
        assert!((Color::rgb(0).contrast(light) - 21.0).abs() < 0.01);
    }
}
