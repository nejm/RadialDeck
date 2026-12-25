pub mod hooks;

/// Marks events injected by this app (`dwExtraInfo`), so our own hooks ignore them.
pub const INJECTED_TAG: usize = 0x5244_4B31;
