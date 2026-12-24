//! What claunch1ms knows without asking Windows.
//!
//! - [`model`]: the configuration: pages of items on a grid, and settings;
//! - [`store`]: reading and writing it so that nothing gets lost;
//! - [`search`]: finding an item by a few letters, pinyin included;
//! - [`hotkey`]: key chords such as `Alt+Q`;
//! - [`claunch`]: taking over the settings of CLaunch 4;
//! - [`i18n`]: languages and texts;
//! - [`release`]: comparing versions.

#![forbid(unsafe_code)]

pub mod claunch;
pub mod hotkey;
pub mod i18n;
pub mod model;
pub mod release;
pub mod search;
pub mod store;

pub use hotkey::Hotkey;
pub use model::{Config, Corner, Item, Kind, Page};
