//! How the logic reaches the window: actions that go out and changes that come in.

use futures::channel::mpsc::{UnboundedSender, unbounded};

use crate::state::{Action, AppState};

pub type Update = Box<dyn FnOnce(&mut AppState) + Send>;
type Handler = Box<dyn Fn(&Action, &AppState, &Ui) -> bool>;

/// Thread-safe handle to change the view state from any thread (gpui's counterpart of
/// Slint's `upgrade_in_event_loop`). Updates are applied in order on the UI thread.
#[derive(Clone)]
pub struct Ui {
    pub(super) tx: UnboundedSender<Update>,
}

impl Ui {
    /// A handle whose updates go to the returned receiver instead of a window (tests, CLI).
    pub fn detached() -> (Self, futures::channel::mpsc::UnboundedReceiver<Update>) {
        let (tx, rx) = unbounded();
        (Self { tx }, rx)
    }

    pub fn update(&self, f: impl FnOnce(&mut AppState) + Send + 'static) {
        let _ = self.tx.unbounded_send(Box::new(f));
    }
}

/// Action handlers registered by the feature modules' `bind` functions.
#[derive(Default)]
pub struct Bindings {
    pub(super) handlers: Vec<Handler>,
}

impl Bindings {
    /// Registers a handler; it returns `true` when it handled the action.
    pub fn on(&mut self, handler: impl Fn(&Action, &AppState, &Ui) -> bool + 'static) {
        self.handlers.push(Box::new(handler));
    }
}
