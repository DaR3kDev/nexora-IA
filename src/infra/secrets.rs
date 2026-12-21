//! API tokens in the operating system's secure store: Windows Credential Manager,
//! macOS Keychain, or the Secret Service on Linux. Never written to settings or logs.

use anyhow::{Context, Result};

const SERVICE: &str = "NexoraIA";

fn entry(id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, id)
        .context("No se pudo abrir el almacén seguro de credenciales del sistema")
}

pub fn get(id: &str) -> Option<String> {
    entry(id)
        .ok()?
        .get_password()
        .ok()
        .filter(|k| !k.is_empty())
}

pub fn set(id: &str, token: &str) -> Result<()> {
    entry(id)?
        .set_password(token)
        .context("No se pudo guardar el token en el almacén seguro del sistema")
}

pub fn delete(id: &str) -> Result<()> {
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e).context("No se pudo borrar el token"),
    }
}

/// "••••3f9a": enough to recognise a token without revealing it.
pub fn hint(token: &str) -> String {
    let tail: String = token
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_shows_only_the_tail() {
        assert_eq!(hint("sk-abcdef123456"), "••••3456");
        assert_eq!(hint("ab"), "••••ab");
    }

    /// Touches the real system store: `cargo test -- --ignored secrets`.
    #[test]
    #[ignore]
    fn round_trip_in_system_store() {
        let id = "nexora-selftest";
        set(id, "valor-de-prueba").unwrap();
        assert_eq!(get(id).as_deref(), Some("valor-de-prueba"));
        delete(id).unwrap();
        assert_eq!(get(id), None);
        delete(id).unwrap();
    }
}
