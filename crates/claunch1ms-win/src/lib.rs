//! Everything claunch1ms asks of Windows. All `unsafe` code is here.
//!
//! The background program: [`main_window`] (where everything arrives),
//! [`input`] (hotkeys, the desktop, the corners), [`popup`] (showing and
//! hiding the launcher), [`glass`] (what lies behind the icons), [`drop`] (what
//! is dragged into it), [`tray`].
//!
//! Short-lived helpers, each in a process of its own: [`launch`] (with
//! [`running`] and [`elevation`]) and [`icons`].
//!
//! The settings: [`window`], [`link`], [`startup`], [`web`].
//!
//! For all windows: [`text_size`].

pub mod clipboard;
pub mod drop;
pub mod elevation;
mod frost;
pub mod glass;
pub mod icons;
pub mod input;
pub mod journal;
pub mod launch;
pub mod link;
pub mod main_window;
pub mod popup;
pub mod process;
pub mod running;
mod signal;
pub mod startup;
pub mod text_size;
pub mod tray;
pub mod web;
mod wide;
pub mod window;

pub use signal::Signal;
