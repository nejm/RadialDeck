use super::Browser;

/// The example from the spec, which is also the built-in config.
const DEFAULT: &str = include_str!("../../assets/default-config.json");
/// Its only browser item, replaced by the profiles found.
const SAMPLE_PROFILE: &str = r#"        { "label": "Personal", "icon": "user", "action": { "type": "browser", "browser": "brave", "profile": "Default" } }
"#;

/// A browser profile found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserProfile {
    pub browser: Browser,
    /// Folder name, such as `Profile 1`.
    pub folder: String,
    /// Name shown by the browser.
    pub name: String,
}

/// The text of the config file created on first run.
pub fn first_run(profiles: &[BrowserProfile]) -> String {
    let items: Vec<String> = profiles
        .iter()
        .take(super::MAX_GROUP_ITEMS)
        .map(|profile| {
            let is_shared = |other: &BrowserProfile| {
                other.name == profile.name && other.browser != profile.browser
            };
            let label = if profiles.iter().any(is_shared) {
                format!("{} ({})", profile.name, profile.browser.name())
            } else {
                profile.name.clone()
            };
            format!(
                r#"        {{ "label": {}, "icon": "user", "action": {{ "type": "browser", "browser": "{}", "profile": {} }} }}"#,
                json_string(&label),
                profile.browser.key(),
                json_string(&profile.folder),
            )
        })
        .collect();
    let mut items = items.join(",\n");
    if !items.is_empty() {
        items.push('\n');
    }
    DEFAULT
        .replace("\r\n", "\n")
        .replace(SAMPLE_PROFILE, &items)
}

fn json_string(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Direction;
    use crate::config::{Action, Content, parse};

    fn profile(browser: Browser, folder: &str, name: &str) -> BrowserProfile {
        BrowserProfile {
            browser,
            folder: folder.into(),
            name: name.into(),
        }
    }

    /// Label, browser and profile of each generated item.
    fn generated(profiles: &[BrowserProfile]) -> Vec<(String, Browser, String)> {
        let config = parse(&first_run(profiles)).unwrap();
        let Content::Group(items) = &config.menu.get(Direction::Right).unwrap().content else {
            panic!("not a group")
        };
        items
            .iter()
            .map(|item| match &item.action {
                Action::Browser(b) => (item.label.clone(), b.browser, b.profile.clone()),
                _ => panic!("not a browser item"),
            })
            .collect()
    }

    #[test]
    fn fills_the_browser_group() {
        let found = [
            profile(Browser::Brave, "Default", "Perso \"é\""),
            profile(Browser::Brave, "Profile 1", "Work"),
            profile(Browser::Chrome, "Default", "Work"),
        ];
        assert_eq!(
            generated(&found),
            [
                ("Perso \"é\"".into(), Browser::Brave, "Default".into()),
                ("Work (Brave)".into(), Browser::Brave, "Profile 1".into()),
                ("Work (Chrome)".into(), Browser::Chrome, "Default".into()),
            ]
        );
    }

    #[test]
    fn handles_none_and_too_many() {
        assert_eq!(generated(&[]), []);
        let many: Vec<_> = (0..12)
            .map(|i| profile(Browser::Edge, &format!("Profile {i}"), &format!("P{i}")))
            .collect();
        assert_eq!(generated(&many).len(), 8);
    }
}
