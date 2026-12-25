//! The two state machines: the trigger (when the wheel opens and closes) and the open wheel
//! (what is selected).

mod trigger;
mod wheel;

pub use trigger::{Effect, Event, Position, Reaction, Trigger};
pub use wheel::{Selection, Target, Wheel};
