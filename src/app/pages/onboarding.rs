//! First-run guide: welcome, install what is missing, choose the AI. Shown once; the
//! steps reuse the setup and IA actions, so this module only records that it was done.

use nexora_ui::{Action, Bindings};

use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings;
use crate::infra::diagnostics;

pub fn bind(bindings: &mut Bindings, session: Shared) {
    bindings.on(move |action, _state, ui| {
        if !matches!(action, Action::FinishOnboarding) {
            return false;
        }
        let mut s = session.guard();
        s.settings.onboarded = true;
        if let Err(e) = settings::save(&s.settings) {
            diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
        }
        ui.update(|st| st.onboarding = false);
        true
    });
}
