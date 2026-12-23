//! Nexora IA's interface, built with gpui.
//!
//! This crate only holds views and view state. The app logic lives in the root crate
//! and plugs in through [`Bindings`] (each feature module has a `bind`), and worker
//! threads send changes back with [`Ui::update`]. Being a separate crate also means a
//! change to the logic does not recompile the views, and the other way round.

mod assistant;
mod download;
mod editor;
mod history;
mod icons;
mod input;
mod kick;
mod layout;
mod markdown;
mod onboarding;
mod page;
mod picture;
mod providers;
mod review;
mod setup;
mod sidebar;
mod skills;
mod social;
mod state;
mod studio;
mod text_look;
mod theme;
mod toast;
mod usage;
mod widgets;
mod window;
mod work;

pub use download::{Download, Stage};
pub use input::{Submitted, TextInput, bind_keys};
pub use picture::Picture;
pub use state::*;
pub use text_look::{Follow, LookOf, TextBorder, TextLook};
pub use window::{Bindings, MainWindow, Ui, Update, run};
pub use work::{LineKind, Spotted, clock};
