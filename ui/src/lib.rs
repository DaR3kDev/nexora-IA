//! Nexora IA's interface, built with gpui.
//!
//! This crate only holds views and view state. The app logic lives in the root crate
//! and plugs in through [`Bindings`] (each feature module has a `bind`), and worker
//! threads send changes back with [`Ui::update`]. Being a separate crate also means a
//! change to the logic does not recompile the views, and the other way round.

mod pages;
mod parts;
mod shell;
mod state;

pub use pages::studio::work::{LineKind, Spotted, clock};
pub use parts::camera::CameraBox;
pub use parts::download::{Download, Stage};
pub use parts::input::{Submitted, TextInput, bind_keys};
pub use parts::picture::Picture;
pub use parts::text_look::{Follow, LookOf, TextBorder, TextLook};
pub use parts::undo::Undo;
pub use shell::bridge::{Bindings, Ui, Update};
pub use shell::window::{MainWindow, run};
pub use state::*;
