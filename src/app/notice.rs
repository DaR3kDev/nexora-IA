//! Turns errors into notices for the window: what happened and, when it is known, the
//! button that solves it.

use anyhow::Error;
use nexora_ui::{Action, Place, Toast, ToastKind};

/// What solves an error, told by its text: it has gone through several layers by now.
fn cure(text: &str) -> Option<Toast> {
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let need = Toast::need("");
    Some(
        if has(&[
            "Falta instalar",
            "No se encontró whisper",
            "No se encontró 'ff",
            "No se encontró ollama",
            "no tiene modelos instalados",
        ]) {
            need.act("Instalar lo que falta", Action::InstallAll)
        } else if has(&["Ollama no está", "Ollama no responde"]) {
            need.go("Ver qué falta", Place::Setup)
        } else if has(&["pestaña IA", "pestaña «IA»", "página «IA»"]) {
            need.go("Abrir IA", Place::Ai)
        } else if has(&["Espera a que", "espera unos segundos", "Ya hay un trabajo"]) {
            need
        } else {
            return None;
        },
    )
}

/// Something could not be done: a failure, or something the user can solve.
pub fn failed(title: &str, error: &Error) -> Toast {
    let text = format!("{error:#}");
    let toast = cure(&text).unwrap_or_else(|| Toast::failed(""));
    Toast {
        title: title.into(),
        ..toast.text(text)
    }
}

/// Why something cannot start yet. The reason itself is the title.
pub fn blocked(reason: &str) -> Toast {
    let toast = cure(reason).unwrap_or_else(|| Toast::need(""));
    Toast {
        title: reason.trim_end_matches('.').into(),
        kind: ToastKind::Need,
        ..toast
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;
    use nexora_ui::ToastButton;

    use super::*;

    #[test]
    fn what_can_be_solved_has_its_button() {
        let toast = failed(
            "No se pudo",
            &anyhow!("No se encontró whisper.cpp ('whisper-cli')"),
        );
        assert_eq!(toast.kind, ToastKind::Need);
        assert_eq!(toast.title, "No se pudo");
        assert!(matches!(
            toast.button,
            Some((_, ToastButton::Do(Action::InstallAll)))
        ));
        let toast = failed(
            "No se pudo",
            &anyhow!("Falta el token. Pégalo en la pestaña IA y pulsa Guardar."),
        );
        assert!(matches!(
            toast.button,
            Some((_, ToastButton::Go(Place::Ai)))
        ));
    }

    #[test]
    fn the_rest_are_failures_with_their_reason() {
        let toast = failed(
            "No se pudo guardar",
            &anyhow!("disco lleno").context("copiar"),
        );
        assert_eq!(toast.kind, ToastKind::Failed);
        assert_eq!(toast.text, "copiar: disco lleno");
        assert!(toast.button.is_none());
    }

    #[test]
    fn waiting_is_not_a_failure() {
        let toast = blocked("Ya hay un trabajo en marcha.");
        assert_eq!(toast.kind, ToastKind::Need);
        assert_eq!(toast.title, "Ya hay un trabajo en marcha");
    }
}
