/// A screen position in physical pixels.
pub type Position = (i32, i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// `chord` is true when exactly the configured modifiers are held.
    MainKey {
        down: bool,
        chord: bool,
    },
    Esc {
        down: bool,
    },
    SideButton {
        down: bool,
        at: Position,
    },
    RightButton {
        down: bool,
    },
    Move {
        at: Position,
    },
    HoldElapsed,
    /// The UI closed the wheel by itself (display change, session lock).
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    /// Open at the current cursor position.
    OpenAtCursor,
    OpenAt(Position),
    PointerMoved,
    CommitAtCursor,
    CommitAt(Position),
    Cancel,
    StartHoldTimer,
    ReplayClick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub swallow: bool,
    pub effect: Effect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    KeyOpen,
    /// Cancelled, but the main key is still down and still ours.
    KeyDraining,
    ButtonPending(Position),
    ButtonOpen,
    ButtonDraining,
}

/// Decides when the wheel opens and closes, and which input events the app keeps for itself.
pub struct Trigger {
    move_px: i64,
    phase: Phase,
    // Set when we swallowed the press, so the matching release is swallowed too.
    owns_esc: bool,
    owns_right: bool,
}

const PASS: Reaction = Reaction {
    swallow: false,
    effect: Effect::None,
};

fn swallow(effect: Effect) -> Reaction {
    Reaction {
        swallow: true,
        effect,
    }
}

fn pass(effect: Effect) -> Reaction {
    Reaction {
        swallow: false,
        effect,
    }
}

impl Trigger {
    /// `move_px`: how far the pointer moves before a held side button opens the wheel.
    pub fn new(move_px: u32) -> Self {
        Self {
            move_px: i64::from(move_px),
            phase: Phase::default(),
            owns_esc: false,
            owns_right: false,
        }
    }

    /// Forgets everything, for example after a panic.
    pub fn reset(&mut self) {
        *self = Self {
            phase: Phase::default(),
            owns_esc: false,
            owns_right: false,
            ..*self
        };
    }

    pub fn is_pending(&self) -> bool {
        matches!(self.phase, Phase::ButtonPending(_))
    }

    fn is_open(&self) -> bool {
        matches!(self.phase, Phase::KeyOpen | Phase::ButtonOpen)
    }

    fn drain(&mut self) {
        self.phase = match self.phase {
            Phase::KeyOpen => Phase::KeyDraining,
            Phase::ButtonOpen => Phase::ButtonDraining,
            other => other,
        };
    }

    pub fn handle(&mut self, event: Event) -> Reaction {
        match event {
            Event::MainKey { down: true, chord } => match self.phase {
                Phase::Idle if chord => {
                    self.phase = Phase::KeyOpen;
                    swallow(Effect::OpenAtCursor)
                }
                Phase::KeyOpen | Phase::KeyDraining => swallow(Effect::None),
                _ => PASS,
            },
            Event::MainKey { down: false, .. } => match self.phase {
                Phase::KeyOpen => {
                    self.phase = Phase::Idle;
                    swallow(Effect::CommitAtCursor)
                }
                Phase::KeyDraining => {
                    self.phase = Phase::Idle;
                    swallow(Effect::None)
                }
                _ => PASS,
            },
            Event::SideButton { down: true, at } => match self.phase {
                Phase::Idle => {
                    self.phase = Phase::ButtonPending(at);
                    swallow(Effect::StartHoldTimer)
                }
                _ => PASS,
            },
            Event::SideButton { down: false, at } => match self.phase {
                Phase::ButtonPending(_) => {
                    self.phase = Phase::Idle;
                    swallow(Effect::ReplayClick)
                }
                Phase::ButtonOpen => {
                    self.phase = Phase::Idle;
                    swallow(Effect::CommitAt(at))
                }
                Phase::ButtonDraining => {
                    self.phase = Phase::Idle;
                    swallow(Effect::None)
                }
                _ => PASS,
            },
            Event::Move { at } => match self.phase {
                // Open on the press point, so a fast flick keeps its direction.
                Phase::ButtonPending(start)
                    if distance_squared(start, at) > self.move_px * self.move_px =>
                {
                    self.phase = Phase::ButtonOpen;
                    pass(Effect::OpenAt(start))
                }
                _ if self.is_open() => pass(Effect::PointerMoved),
                _ => PASS,
            },
            Event::HoldElapsed => match self.phase {
                Phase::ButtonPending(start) => {
                    self.phase = Phase::ButtonOpen;
                    pass(Effect::OpenAt(start))
                }
                _ => PASS,
            },
            Event::Esc { down } => {
                let open = self.is_open();
                let reaction = cancel_press(open, down, &mut self.owns_esc);
                if reaction.effect == Effect::Cancel {
                    self.drain();
                }
                reaction
            }
            Event::RightButton { down } => {
                let open = self.is_open();
                let reaction = cancel_press(open, down, &mut self.owns_right);
                if reaction.effect == Effect::Cancel {
                    self.drain();
                }
                reaction
            }
            Event::Closed => {
                self.drain();
                PASS
            }
        }
    }
}

fn cancel_press(open: bool, down: bool, owned: &mut bool) -> Reaction {
    match (down, open, *owned) {
        (true, true, _) => {
            *owned = true;
            swallow(Effect::Cancel)
        }
        // Auto-repeat of the Esc that cancelled the wheel.
        (true, false, true) => swallow(Effect::None),
        (false, _, true) => {
            *owned = false;
            swallow(Effect::None)
        }
        _ => PASS,
    }
}

fn distance_squared(a: Position, b: Position) -> i64 {
    let (dx, dy) = (
        i64::from(b.0) - i64::from(a.0),
        i64::from(b.1) - i64::from(a.1),
    );
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Position = (500, 500);
    const KEY_DOWN: Event = Event::MainKey {
        down: true,
        chord: true,
    };
    const KEY_UP: Event = Event::MainKey {
        down: false,
        chord: false,
    };
    const BUTTON_DOWN: Event = Event::SideButton {
        down: true,
        at: START,
    };
    const BUTTON_UP: Event = Event::SideButton {
        down: false,
        at: START,
    };

    /// Feeds events and checks each reaction.
    fn play(steps: &[(Event, Reaction)]) -> Trigger {
        let mut trigger = Trigger::new(12);
        for (i, &(event, expected)) in steps.iter().enumerate() {
            assert_eq!(trigger.handle(event), expected, "step {i}: {event:?}");
        }
        trigger
    }

    #[test]
    fn keyboard_hold_and_release() {
        let repeat = Event::MainKey {
            down: true,
            chord: false,
        };
        play(&[
            (KEY_DOWN, swallow(Effect::OpenAtCursor)),
            (KEY_DOWN, swallow(Effect::None)),
            // Modifiers may be released first: the key is still ours.
            (repeat, swallow(Effect::None)),
            (Event::Move { at: (1, 1) }, pass(Effect::PointerMoved)),
            (KEY_UP, swallow(Effect::CommitAtCursor)),
            (KEY_UP, PASS),
        ]);
    }

    #[test]
    fn key_without_the_chord_passes() {
        // This is how AltGr + Space arrives: `Chord::matches` refuses it.
        let plain = Event::MainKey {
            down: true,
            chord: false,
        };
        play(&[
            (plain, PASS),
            (Event::Move { at: (1, 1) }, PASS),
            (KEY_UP, PASS),
            (Event::Esc { down: true }, PASS),
            (Event::Esc { down: false }, PASS),
        ]);
    }

    #[test]
    fn button_tap_is_replayed() {
        let trigger = play(&[
            (BUTTON_DOWN, swallow(Effect::StartHoldTimer)),
            (Event::Move { at: (512, 500) }, PASS),
            (BUTTON_UP, swallow(Effect::ReplayClick)),
            // A timer message that was already queued.
            (Event::HoldElapsed, PASS),
        ]);
        assert!(!trigger.is_pending());
    }

    #[test]
    fn button_hold() {
        play(&[
            (BUTTON_DOWN, swallow(Effect::StartHoldTimer)),
            (Event::HoldElapsed, pass(Effect::OpenAt(START))),
            (
                Event::SideButton {
                    down: false,
                    at: (600, 500),
                },
                swallow(Effect::CommitAt((600, 500))),
            ),
        ]);
    }

    #[test]
    fn fast_flick_before_the_wheel_is_drawn() {
        play(&[
            (BUTTON_DOWN, swallow(Effect::StartHoldTimer)),
            // Opens on the press point, so the flick keeps its direction.
            (Event::Move { at: (513, 500) }, pass(Effect::OpenAt(START))),
            (
                Event::SideButton {
                    down: false,
                    at: (900, 500),
                },
                swallow(Effect::CommitAt((900, 500))),
            ),
        ]);
    }

    #[test]
    fn esc_cancels_and_is_swallowed() {
        play(&[
            (KEY_DOWN, swallow(Effect::OpenAtCursor)),
            (Event::Esc { down: true }, swallow(Effect::Cancel)),
            (Event::Esc { down: true }, swallow(Effect::None)),
            (Event::Move { at: (1, 1) }, PASS),
            // The held key must not start typing after the cancel.
            (KEY_DOWN, swallow(Effect::None)),
            (KEY_UP, swallow(Effect::None)),
            (Event::Esc { down: false }, swallow(Effect::None)),
            (Event::Esc { down: true }, PASS),
        ]);
    }

    #[test]
    fn right_click_cancels_and_is_swallowed() {
        play(&[
            (BUTTON_DOWN, swallow(Effect::StartHoldTimer)),
            (Event::HoldElapsed, pass(Effect::OpenAt(START))),
            (Event::RightButton { down: true }, swallow(Effect::Cancel)),
            (Event::RightButton { down: false }, swallow(Effect::None)),
            (BUTTON_UP, swallow(Effect::None)),
            (Event::RightButton { down: true }, PASS),
            (Event::RightButton { down: false }, PASS),
        ]);
    }

    #[test]
    fn closed_by_the_ui_runs_nothing() {
        play(&[
            (KEY_DOWN, swallow(Effect::OpenAtCursor)),
            (Event::Closed, PASS),
            (KEY_UP, swallow(Effect::None)),
            (KEY_DOWN, swallow(Effect::OpenAtCursor)),
        ]);
    }

    #[test]
    fn only_one_trigger_at_a_time() {
        play(&[
            (KEY_DOWN, swallow(Effect::OpenAtCursor)),
            (BUTTON_DOWN, PASS),
            (BUTTON_UP, PASS),
            (KEY_UP, swallow(Effect::CommitAtCursor)),
        ]);
        play(&[
            (BUTTON_DOWN, swallow(Effect::StartHoldTimer)),
            (KEY_DOWN, PASS),
            (KEY_UP, PASS),
            (BUTTON_UP, swallow(Effect::ReplayClick)),
        ]);
    }

    #[test]
    fn reset_lets_everything_through() {
        let mut trigger = play(&[
            (KEY_DOWN, swallow(Effect::OpenAtCursor)),
            (Event::Esc { down: true }, swallow(Effect::Cancel)),
        ]);
        trigger.reset();
        assert_eq!(trigger.handle(KEY_UP), PASS);
        assert_eq!(trigger.handle(Event::Esc { down: false }), PASS);
    }
}
