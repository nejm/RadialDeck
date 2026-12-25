//! RadialDeck's logic, free of Windows APIs.
#![forbid(unsafe_code)]

pub mod config;
mod direction;
pub mod interaction;
pub mod layout;

pub use direction::Direction;
