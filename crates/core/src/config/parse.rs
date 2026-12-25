use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use super::model::*;
use super::{Chord, KeyboardTrigger};
use crate::Direction;

/// Why a config was refused, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// Malformed JSON, or a missing, unknown or wrongly typed field.
    Json {
        line: usize,
        column: usize,
        message: String,
    },
    /// Well-formed, but a value breaks a rule. `path` looks like `menu.up.items[2].label`.
    Invalid { path: String, message: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            Self::Invalid { path, message } => write!(f, "{path}: {message}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<serde_json::Error> for ConfigError {
    fn from(error: serde_json::Error) -> Self {
        let (line, column) = (error.line(), error.column());
        let full = error.to_string();
        let suffix = format!(" at line {line} column {column}");
        Self::Json {
            line,
            column,
            message: full.strip_suffix(&suffix).unwrap_or(&full).to_owned(),
        }
    }
}

fn invalid(path: impl Into<String>, message: impl Into<String>) -> ConfigError {
    ConfigError::Invalid {
        path: path.into(),
        message: message.into(),
    }
}

// The file as written. Unknown fields are refused, so that typos are reported.

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
struct RawConfig {
    version: u32,
    theme: Theme,
    start_with_windows: bool,
    #[serde(deserialize_with = "object")]
    triggers: RawTriggers,
    #[serde(deserialize_with = "object")]
    accents: RawAccents,
    #[serde(deserialize_with = "object")]
    menu: RawMenu,
}

impl Default for RawConfig {
    fn default() -> Self {
        Self {
            version: VERSION,
            theme: Theme::default(),
            start_with_windows: false,
            triggers: RawTriggers::default(),
            accents: RawAccents::default(),
            menu: RawMenu::default(),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawTriggers {
    #[serde(deserialize_with = "object")]
    keyboard: RawKeyboard,
    #[serde(deserialize_with = "object")]
    mouse: MouseTrigger,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawKeyboard {
    enabled: Option<bool>,
    keys: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawAccents {
    segments: Option<String>,
    glass: Option<String>,
    cards: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
struct RawMenu {
    up: Option<RawEntry>,
    up_right: Option<RawEntry>,
    right: Option<RawEntry>,
    down_right: Option<RawEntry>,
    down: Option<RawEntry>,
    down_left: Option<RawEntry>,
    left: Option<RawEntry>,
    up_left: Option<RawEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    label: String,
    icon: Option<String>,
    items: Option<Vec<Item>>,
    action: Option<Action>,
}

/// Serde also reads structs from arrays, so `"menu": []` would silently mean an empty menu.
fn object<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct ObjectOnly<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectOnly<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_map(ObjectOnly(PhantomData))
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    // Some editors save UTF-8 with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut json = serde_json::Deserializer::from_str(text);
    let raw: RawConfig = object(&mut json)?;
    json.end()?;
    if raw.version != VERSION {
        return Err(invalid(
            "version",
            format!("{} is not supported, expected {VERSION}", raw.version),
        ));
    }
    Ok(Config {
        theme: raw.theme,
        start_with_windows: raw.start_with_windows,
        triggers: triggers(raw.triggers)?,
        accents: accents(&raw.accents)?,
        menu: menu(raw.menu)?,
    })
}

fn triggers(raw: RawTriggers) -> Result<Triggers, ConfigError> {
    let mut keyboard = KeyboardTrigger::default();
    if let Some(enabled) = raw.keyboard.enabled {
        keyboard.enabled = enabled;
    }
    if let Some(keys) = &raw.keyboard.keys {
        keyboard.chord = Chord::parse(keys).map_err(|m| invalid("triggers.keyboard.keys", m))?;
    }
    let in_range = |name: &str, value: u32, max: u32| {
        if (1..=max).contains(&value) {
            Ok(())
        } else {
            Err(invalid(
                format!("triggers.mouse.{name}"),
                format!("must be between 1 and {max}"),
            ))
        }
    };
    in_range("holdMs", raw.mouse.hold_ms, 2000)?;
    in_range("movePx", raw.mouse.move_px, 200)?;
    Ok(Triggers {
        keyboard,
        mouse: raw.mouse,
    })
}

fn accents(raw: &RawAccents) -> Result<Accents, ConfigError> {
    let default = Accents::default();
    let color = |name: &str, text: &Option<String>, fallback: Color| match text {
        None => Ok(fallback),
        Some(text) => parse_color(text).ok_or_else(|| {
            invalid(
                format!("accents.{name}"),
                "must be a color such as \"#FFB224\"",
            )
        }),
    };
    Ok(Accents {
        segments: color("segments", &raw.segments, default.segments)?,
        glass: color("glass", &raw.glass, default.glass)?,
        cards: color("cards", &raw.cards, default.cards)?,
    })
}

fn parse_color(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    // from_str_radix alone would accept a sign.
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().map(Color::rgb)
}

fn menu(raw: RawMenu) -> Result<Menu, ConfigError> {
    // Same order as Direction::ALL.
    let raw = [
        raw.up,
        raw.up_right,
        raw.right,
        raw.down_right,
        raw.down,
        raw.down_left,
        raw.left,
        raw.up_left,
    ];
    let mut menu = Menu::default();
    for (direction, raw) in Direction::ALL.into_iter().zip(raw) {
        if let Some(raw) = raw {
            let path = format!("menu.{}", direction.name());
            menu.entries[direction.index()] = Some(entry(raw, &path)?);
        }
    }
    Ok(menu)
}

fn entry(raw: RawEntry, path: &str) -> Result<Entry, ConfigError> {
    not_blank(&raw.label, path, "label")?;
    let content = match (raw.items, raw.action) {
        (Some(_), Some(_)) => {
            return Err(invalid(path, "has both \"items\" and \"action\", keep one"));
        }
        (None, None) => return Err(invalid(path, "needs either \"items\" or \"action\"")),
        (None, Some(action)) => {
            check_action(&action, path)?;
            Content::Action(action)
        }
        (Some(items), None) => {
            if items.len() > MAX_GROUP_ITEMS {
                return Err(invalid(
                    format!("{path}.items"),
                    format!(
                        "has {} items, the maximum is {MAX_GROUP_ITEMS}",
                        items.len()
                    ),
                ));
            }
            for (i, item) in items.iter().enumerate() {
                let path = format!("{path}.items[{i}]");
                not_blank(&item.label, &path, "label")?;
                check_action(&item.action, &path)?;
            }
            Content::Group(items)
        }
    };
    Ok(Entry {
        label: raw.label,
        icon: raw.icon,
        content,
    })
}

fn check_action(action: &Action, path: &str) -> Result<(), ConfigError> {
    let (value, field) = match action {
        Action::Folder(folder) => (&folder.path, "action.path"),
        Action::Browser(browser) => (&browser.profile, "action.profile"),
        Action::Program(program) => (&program.path, "action.path"),
        Action::Terminal(terminal) => (&terminal.path, "action.path"),
    };
    not_blank(value, path, field)
}

fn not_blank(value: &str, path: &str, field: &str) -> Result<(), ConfigError> {
    if value.trim().is_empty() {
        return Err(invalid(format!("{path}.{field}"), "must not be empty"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOLDER: &str = r#"{ "label": "A", "action": { "type": "folder", "path": "C:\\" } }"#;

    fn path_of(text: &str) -> String {
        match parse(text) {
            Err(ConfigError::Invalid { path, .. }) => path,
            other => panic!("expected a validation error, got {other:?}"),
        }
    }

    fn json_error(text: &str) -> (usize, String) {
        match parse(text) {
            Err(ConfigError::Json { line, message, .. }) => (line, message),
            other => panic!("expected a JSON error, got {other:?}"),
        }
    }

    /// The example must stay the one from the spec, so read it from there.
    #[test]
    fn spec_example_is_valid() {
        let spec = include_str!("../../../../RadialDeck-SPEC.md").replace("\r\n", "\n");
        let json = spec
            .split_once("```json\n")
            .and_then(|(_, rest)| rest.split_once("```"))
            .expect("no JSON example in the spec")
            .0;
        let config = parse(json).unwrap();
        assert_eq!(config.theme, Theme::Segments);
        assert_eq!(config.triggers, Triggers::default());
        assert_eq!(config.accents, Accents::default());

        let up = config.menu.get(Direction::Up).unwrap();
        assert_eq!(
            (up.label.as_str(), up.icon.as_deref()),
            ("Folders", Some("folder"))
        );
        let Content::Group(items) = &up.content else {
            panic!("up is not a group")
        };
        assert_eq!(
            items[0].action,
            Action::Folder(FolderAction {
                path: r"%USERPROFILE%\Documents".into()
            })
        );
        assert!(matches!(
            config.menu.get(Direction::UpLeft).unwrap().content,
            Content::Action(_)
        ));
        assert!(config.menu.get(Direction::DownRight).is_none());
    }

    #[test]
    fn missing_fields_use_defaults() {
        assert_eq!(parse("{}").unwrap(), Config::default());
        let config = parse(
            r#"{ "triggers": { "mouse": { "holdMs": 300 }, "keyboard": { "enabled": false } } }"#,
        )
        .unwrap();
        assert_eq!(config.triggers.mouse.hold_ms, 300);
        assert_eq!(config.triggers.mouse.move_px, 12);
        assert!(!config.triggers.keyboard.enabled);
        assert_eq!(config.triggers.keyboard.chord, Chord::default());
    }

    #[test]
    fn action_defaults() {
        let action = |json: &str| {
            let text = format!(r#"{{ "menu": {{ "up": {{ "label": "A", "action": {json} }} }} }}"#);
            match parse(&text).unwrap().menu.get(Direction::Up).unwrap() {
                Entry {
                    content: Content::Action(action),
                    ..
                } => action.clone(),
                _ => unreachable!(),
            }
        };
        let if_running = |json| match action(json) {
            Action::Program(program) => program.if_running(),
            _ => unreachable!(),
        };
        assert_eq!(
            if_running(r#"{"type":"program","path":"a"}"#),
            IfRunning::Focus
        );
        assert_eq!(
            if_running(r#"{"type":"program","path":"a","args":["x"]}"#),
            IfRunning::New
        );
        assert_eq!(
            if_running(r#"{"type":"program","path":"a","args":["x"],"ifRunning":"focus"}"#),
            IfRunning::Focus
        );
        assert!(matches!(
            action(r#"{"type":"terminal","path":"a"}"#),
            Action::Terminal(terminal)
                if terminal.shell() == Shell::Powershell && terminal.command.is_none()
        ));
        assert!(matches!(
            action(r#"{"type":"browser","browser":"edge"}"#),
            Action::Browser(browser) if browser.profile == "Default"
        ));
    }

    #[test]
    fn missing_required_fields_are_reported() {
        let (line, message) = json_error("{ \"menu\": {\n \"up\": { \"items\": [] } } }");
        assert_eq!(line, 2);
        assert!(message.contains("`label`"), "{message}");
        let (_, message) =
            json_error(r#"{"menu":{"up":{"label":"A","action":{"type":"folder"}}}}"#);
        assert!(message.contains("`path`"), "{message}");
        assert_eq!(path_of(r#"{"menu":{"up":{"label":"A"}}}"#), "menu.up");
    }

    #[test]
    fn group_size_limit() {
        let group = |count: usize| {
            let items = vec![FOLDER; count].join(",");
            format!(r#"{{"menu":{{"downLeft":{{"label":"G","items":[{items}]}}}}}}"#)
        };
        assert!(parse(&group(0)).is_ok());
        assert!(parse(&group(8)).is_ok());
        assert_eq!(path_of(&group(9)), "menu.downLeft.items");
    }

    #[test]
    fn items_with_action_is_refused() {
        let text = format!(
            r#"{{"menu":{{"left":{{"label":"G","items":[{FOLDER}],"action":{{"type":"folder","path":"a"}}}}}}}}"#
        );
        assert_eq!(path_of(&text), "menu.left");
    }

    #[test]
    fn malformed_json_has_a_location() {
        assert_eq!(json_error("{\n  \"theme\": \"glass\",\n}").0, 3);
        assert_eq!(json_error("").0, 1);
        assert!(parse("{} {}").is_err(), "trailing content");
        for text in ["[]", r#"{"menu":[]}"#, r#"{"triggers":{"mouse":[]}}"#] {
            assert!(json_error(text).1.contains("expected an object"));
        }
        let shown = parse("{\n  oops").unwrap_err().to_string();
        assert!(shown.starts_with("line 2, column 3: "), "{shown}");
        assert!(!shown.contains(" at line"), "{shown}");
    }

    #[test]
    fn typos_are_reported() {
        assert!(json_error(r#"{"them":"glass"}"#).1.contains("`them`"));
        assert!(json_error(r#"{"theme":"glas"}"#).1.contains("`glas`"));
        assert!(
            json_error(r#"{"menu":{"upleft":null}}"#)
                .1
                .contains("`upleft`")
        );
        let (_, message) = json_error(
            r#"{"menu":{"up":{"label":"A","action":{"type":"folder","path":"a","pth":1}}}}"#,
        );
        assert!(message.contains("`pth`"), "{message}");
        // Nested submenus do not exist.
        let nested = r#"{"menu":{"up":{"label":"A","items":[{"label":"B","items":[]}]}}}"#;
        assert!(json_error(nested).1.contains("`items`"));
    }

    #[test]
    fn invalid_values_name_their_path() {
        for (text, path) in [
            (r#"{"version":2}"#, "version"),
            (r##"{"accents":{"glass":"#12345"}}"##, "accents.glass"),
            (r##"{"accents":{"cards":"#+12345"}}"##, "accents.cards"),
            (
                r#"{"triggers":{"keyboard":{"keys":"Ctrl"}}}"#,
                "triggers.keyboard.keys",
            ),
            (
                r#"{"triggers":{"mouse":{"holdMs":0}}}"#,
                "triggers.mouse.holdMs",
            ),
            (
                r#"{"triggers":{"mouse":{"movePx":201}}}"#,
                "triggers.mouse.movePx",
            ),
            (
                r#"{"menu":{"up":{"label":" ","items":[]}}}"#,
                "menu.up.label",
            ),
            (
                r#"{"menu":{"up":{"label":"A","items":[{"label":"B","action":{"type":"folder","path":""}}]}}}"#,
                "menu.up.items[0].action.path",
            ),
        ] {
            assert_eq!(path_of(text), path);
        }
    }

    #[test]
    fn byte_order_mark_is_accepted() {
        assert!(parse("\u{feff}{}").is_ok());
    }
}
