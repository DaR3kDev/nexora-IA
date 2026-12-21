//! Nexora IA's interface, built with gpui.
//!
//! This crate only holds views and view state. The app logic lives in the root crate
//! and plugs in through [`Bindings`] (each feature module has a `bind`), and worker
//! threads send changes back with [`Ui::update`]. Being a separate crate also means a
//! change to the logic does not recompile the views, and the other way round.

mod assistant;
mod editor;
mod input;
mod kick;
mod onboarding;
mod providers;
mod setup;
mod sidebar;
mod skills;
mod social;
mod state;
mod studio;
mod theme;
mod widgets;
mod window;

pub use input::{Submitted, TextInput, bind_keys};
pub use state::*;
pub use window::{Bindings, MainWindow, Ui, Update, run};
