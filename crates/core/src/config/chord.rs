/// A keyboard shortcut such as `Ctrl+Alt+Space`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Virtual-key code of the main key.
    pub key: u16,
}

/// Modifier keys currently held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub left_alt: bool,
    pub right_alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Default for Chord {
    fn default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            key: 0x20,
        }
    }
}

impl Chord {
    /// True when exactly the chord's modifiers are held. AltGr is reported as Left Ctrl +
    /// Right Alt, so Right Alt always disqualifies.
    pub fn matches(&self, held: Modifiers) -> bool {
        !held.right_alt
            && held.ctrl == self.ctrl
            && held.left_alt == self.alt
            && held.shift == self.shift
            && held.win == self.win
    }

    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let mut chord = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: 0,
        };
        for part in text.split('+').map(str::trim) {
            let modifier = match part.to_ascii_lowercase().as_str() {
                "ctrl" => &mut chord.ctrl,
                "alt" => &mut chord.alt,
                "shift" => &mut chord.shift,
                "win" => &mut chord.win,
                "esc" | "escape" => return Err("Esc is reserved for cancelling".into()),
                name => {
                    let key = key_code(name).ok_or_else(|| format!("unknown key \"{part}\""))?;
                    if chord.key != 0 {
                        return Err("only one main key is allowed".into());
                    }
                    chord.key = key;
                    continue;
                }
            };
            if std::mem::replace(modifier, true) {
                return Err(format!("\"{part}\" is repeated"));
            }
        }
        if chord.key == 0 {
            return Err("a main key is missing, for example Space".into());
        }
        let is_function_key = (0x70..=0x87).contains(&chord.key);
        // Shift alone would take over normal typing.
        if !(chord.ctrl || chord.alt || chord.win || is_function_key) {
            return Err("Ctrl, Alt or Win is required".into());
        }
        Ok(chord)
    }
}

fn key_code(name: &str) -> Option<u16> {
    Some(match name {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0D,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" => 0x2E,
        _ => match name.as_bytes() {
            // Letters and digits use their uppercase ASCII code.
            [c] if c.is_ascii_alphanumeric() => u16::from(c.to_ascii_uppercase()),
            [b'f', digits @ ..] if digits.first().is_some_and(|d| (b'1'..=b'9').contains(d)) => {
                let number: u16 = name[1..].parse().ok()?;
                if number > 24 {
                    return None;
                }
                0x6F + number
            }
            _ => return None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL_ALT: Modifiers = Modifiers {
        ctrl: true,
        left_alt: true,
        right_alt: false,
        shift: false,
        win: false,
    };

    #[test]
    fn parses_chords() {
        assert_eq!(Chord::parse("Ctrl+Alt+Space"), Ok(Chord::default()));
        assert_eq!(Chord::parse(" alt + CTRL + space "), Ok(Chord::default()));
        assert_eq!(Chord::parse("Win+a").unwrap().key, 0x41);
        assert_eq!(Chord::parse("Ctrl+F").unwrap().key, 0x46);
        assert_eq!(Chord::parse("F1").unwrap().key, 0x70);
        assert_eq!(Chord::parse("Shift+F24").unwrap().key, 0x87);
    }

    #[test]
    fn rejects_bad_chords() {
        for text in [
            "",
            "Ctrl",
            "Ctrl+",
            "Ctrl+Foo",
            "Ctrl+A+B",
            "Ctrl+Ctrl+A",
            "Space",
            "Shift+A",
            "Ctrl+Esc",
            "F0",
            "F25",
            "Ctrl+é",
        ] {
            assert!(Chord::parse(text).is_err(), "{text:?} was accepted");
        }
    }

    #[test]
    fn altgr_never_matches() {
        let chord = Chord::default();
        assert!(chord.matches(CTRL_ALT));
        let altgr = Modifiers {
            left_alt: false,
            right_alt: true,
            ..CTRL_ALT
        };
        assert!(!chord.matches(altgr));
        assert!(!chord.matches(Modifiers {
            right_alt: true,
            ..CTRL_ALT
        }));
        // Nor does it count as plain Ctrl.
        assert!(!Chord::parse("Ctrl+Space").unwrap().matches(altgr));
    }

    #[test]
    fn extra_or_missing_modifiers_do_not_match() {
        let chord = Chord::default();
        assert!(!chord.matches(Modifiers::default()));
        assert!(!chord.matches(Modifiers {
            shift: true,
            ..CTRL_ALT
        }));
        assert!(!chord.matches(Modifiers {
            win: true,
            ..CTRL_ALT
        }));
    }
}
