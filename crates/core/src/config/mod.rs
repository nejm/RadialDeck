//! The config file: models, parsing and validation.

mod chord;
mod edit;
mod first_run;
mod model;
mod parse;

pub use chord::{Chord, Modifiers};
pub use edit::set_value;
pub use first_run::{BrowserProfile, first_run};
pub use model::*;
pub use parse::{ConfigError, parse};
