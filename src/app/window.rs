//! Remembers the size of the window for the next time.

use nexora_ui::{Action, Bindings};

use crate::app::session::{Shared, UiMutexExt};
use crate::infra::{diagnostics, home};

pub fn bind(bindings: &mut Bindings, session: Shared) {
    bindings.on(move |action, _state, _ui| {
        let Action::WindowClosed(size) = action else {
            return false;
        };
        let mut s = session.guard();
        s.settings.window = Some((size.width, size.height, size.maximized));
        if let Err(e) = home::save_settings(&s.settings) {
            diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
        }
        true
    });
}
