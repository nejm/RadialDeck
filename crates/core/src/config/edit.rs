use std::collections::HashMap;

use serde_json::value::RawValue;

use super::ConfigError;

/// Changes one top-level value and leaves the rest of the text exactly as written.
pub fn set_value(
    text: &str,
    key: &str,
    value: impl Into<serde_json::Value>,
) -> Result<String, ConfigError> {
    let value = value.into().to_string();
    let json = text.strip_prefix('\u{feff}').unwrap_or(text);
    let fields: HashMap<String, &RawValue> = serde_json::from_str(json)?;
    if let Some(old) = fields.get(key) {
        // A raw value is a slice of the text it was read from.
        let start = old.get().as_ptr() as usize - text.as_ptr() as usize;
        let end = start + old.get().len();
        return Ok(format!("{}{value}{}", &text[..start], &text[end..]));
    }
    let after_brace = text.find('{').map_or(0, |brace| brace + 1);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (comma, end) = if fields.is_empty() {
        ("", newline)
    } else {
        (",", "")
    };
    Ok(format!(
        "{}{newline}  \"{key}\": {value}{comma}{end}{}",
        &text[..after_brace],
        &text[after_brace..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Theme, first_run, parse};

    #[test]
    fn replaces_only_the_value() {
        let text = "\u{feff}{\r\n  \"a\" : {\"theme\": \"é\"},\r\n\t\"theme\":   \"segments\"  }";
        assert_eq!(
            set_value(text, "theme", "glass").unwrap(),
            "\u{feff}{\r\n  \"a\" : {\"theme\": \"é\"},\r\n\t\"theme\":   \"glass\"  }"
        );
        let text = first_run(&[]);
        let changed = set_value(&text, "theme", "glass").unwrap();
        assert_eq!(parse(&changed).unwrap().theme, Theme::Glass);
        assert_eq!(set_value(&changed, "theme", "segments").unwrap(), text);
        let changed = set_value(&text, "startWithWindows", true).unwrap();
        assert!(parse(&changed).unwrap().start_with_windows);
    }

    #[test]
    fn adds_a_missing_value() {
        for text in ["{}", "{ }", "{\n  \"version\": 1\n}", "{\"version\":1}"] {
            let changed = set_value(text, "theme", "glass").unwrap();
            assert_eq!(parse(&changed).unwrap().theme, Theme::Glass, "{changed}");
        }
        assert_eq!(
            set_value("{\n  \"version\": 1\n}", "theme", "glass").unwrap(),
            "{\n  \"theme\": \"glass\",\n  \"version\": 1\n}"
        );
    }

    #[test]
    fn refuses_a_broken_file() {
        assert!(set_value("{ oops", "theme", "glass").is_err());
        assert!(set_value("", "theme", "glass").is_err());
    }
}
