//! The keys that work on any page and those that open each one.

use gpui::KeyBinding;

/// Ctrl+1 to Ctrl+9 (Cmd on a Mac) open the pages, in the order of the bar.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = nexora, no_json)]
pub(super) struct GoTo(pub(super) usize);

pub(crate) const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "⌘ "
} else {
    "Ctrl "
};
pub(crate) const OPEN_KEY: &str = if cfg!(target_os = "macos") {
    "⌘ O"
} else {
    "Ctrl O"
};
pub(crate) const GENERATE_KEY: &str = if cfg!(target_os = "macos") {
    "⌘ Enter"
} else {
    "Ctrl Enter"
};

gpui::actions!(
    nexora,
    [
        NextControl,
        PreviousControl,
        OpenVideos,
        Generate,
        CloseNotice,
        Undo,
        Redo
    ]
);

/// Keys that work on any page.
pub(super) fn app_keys() -> [KeyBinding; 8] {
    let (open, generate, undo, redo, again) = if cfg!(target_os = "macos") {
        ("cmd-o", "cmd-enter", "cmd-z", "cmd-shift-z", "cmd-y")
    } else {
        ("ctrl-o", "ctrl-enter", "ctrl-z", "ctrl-shift-z", "ctrl-y")
    };
    [
        KeyBinding::new("tab", NextControl, None),
        KeyBinding::new("shift-tab", PreviousControl, None),
        KeyBinding::new(open, OpenVideos, None),
        KeyBinding::new(generate, Generate, None),
        KeyBinding::new("escape", CloseNotice, None),
        KeyBinding::new(undo, Undo, None),
        KeyBinding::new(redo, Redo, None),
        KeyBinding::new(again, Redo, None),
    ]
}

pub(super) fn page_keys() -> [KeyBinding; 9] {
    let keys = if cfg!(target_os = "macos") {
        [
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
        ]
    } else {
        [
            "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8",
            "ctrl-9",
        ]
    };
    let mut page = 0;
    keys.map(|key| {
        page += 1;
        KeyBinding::new(key, GoTo(page - 1), None)
    })
}
