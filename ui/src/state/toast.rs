//! The notices shown over any page.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Done,
    Info,
    /// The user has to do something.
    Need,
    Failed,
}

/// Where the button of a notice leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Assistant,
    Clips,
    Social,
    Setup,
    Ai,
    Usage,
}

#[derive(Debug, Clone)]
pub enum ToastButton {
    Go(Place),
    Do(Action),
}

/// How something ended, shown over any page. Progress is not told here: it stays next to
/// what is being done.
#[derive(Debug, Clone)]
pub struct Toast {
    /// Given when it is shown.
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub text: String,
    pub button: Option<(String, ToastButton)>,
}

impl Toast {
    fn new(kind: ToastKind, title: impl Into<String>) -> Self {
        Self {
            id: 0,
            kind,
            title: title.into(),
            text: String::new(),
            button: None,
        }
    }

    pub fn done(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Done, title)
    }

    pub fn info(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Info, title)
    }

    pub fn need(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Need, title)
    }

    pub fn failed(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Failed, title)
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn go(mut self, label: impl Into<String>, place: Place) -> Self {
        self.button = Some((label.into(), ToastButton::Go(place)));
        self
    }

    pub fn act(mut self, label: impl Into<String>, action: Action) -> Self {
        self.button = Some((label.into(), ToastButton::Do(action)));
        self
    }
}
