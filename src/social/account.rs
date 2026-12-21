//! Linked accounts. Everything lives in the system's secure store, in two entries per
//! network (Windows limits their size): the user's app keys and the account's token.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::network::{Network, info};
use super::{http, instagram, oauth};
use crate::infra::{diagnostics, secrets};

/// The app the user created in the network's console.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Keys {
    pub id: String,
    pub secret: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    /// "@usuario" or the channel's name.
    pub name: String,
    /// Only Instagram needs it, to know where to publish.
    pub user: String,
    /// Refresh token, or a lasting access token (Instagram).
    pub token: String,
}

/// Short-lived access tokens, only in memory. Held during a refresh, because some networks
/// cancel the refresh token that was just used.
static ACCESS: Mutex<BTreeMap<Network, (String, Instant)>> = Mutex::new(BTreeMap::new());

fn read<T: serde::de::DeserializeOwned>(name: String) -> Option<T> {
    serde_json::from_str(&secrets::get(&name)?).ok()
}

fn keys_entry(network: Network) -> String {
    format!("social-{}-app", info(network).id)
}

fn account_entry(network: Network) -> String {
    format!("social-{}", info(network).id)
}

pub fn keys(network: Network) -> Keys {
    read(keys_entry(network)).unwrap_or_default()
}

pub fn get(network: Network) -> Option<Account> {
    read(account_entry(network))
}

fn save(network: Network, account: &Account) -> Result<()> {
    secrets::set(&account_entry(network), &serde_json::to_string(account)?)
}

fn remember(network: Network, access: String, lasts: Duration) {
    let until = Instant::now() + lasts.saturating_sub(Duration::from_secs(120));
    ACCESS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(network, (access, until));
}

/// Name shown for the account that a token belongs to.
fn name(network: Network, access: &str) -> Result<String> {
    let text = |v: &Value| v.as_str().map(String::from);
    let found = match network {
        Network::YouTube => {
            let answer = oauth::get(
                "https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true",
                access,
            )?;
            return text(&answer["items"][0]["snippet"]["title"])
                .context("Esa cuenta de Google no tiene un canal de YouTube");
        }
        Network::TikTok => text(
            &oauth::get(
                "https://open.tiktokapis.com/v2/user/info/?fields=display_name",
                access,
            )?["data"]["user"]["display_name"],
        ),
        Network::X => {
            text(&oauth::get("https://api.x.com/2/users/me", access)?["data"]["username"])
                .map(|n| format!("@{n}"))
        }
        Network::Instagram => None,
    };
    found.context("La red no dijo de quién es la cuenta")
}

/// Links the account and saves it. Empty `keys.secret` or `token` keep their meaning:
/// not needed by this network.
pub fn link(
    network: Network,
    keys: Keys,
    token: &str,
    cancel: &AtomicBool,
    open: &dyn Fn(&str) -> Result<()>,
) -> Result<Account> {
    let i = info(network);
    ensure!(!keys.id.is_empty(), "Falta «{}»", i.id_label);
    ensure!(
        i.secret_label.is_empty() || !keys.secret.is_empty(),
        "Falta «{}»",
        i.secret_label
    );
    // Saved first: if something fails, there is nothing to paste again.
    secrets::set(&keys_entry(network), &serde_json::to_string(&keys)?)?;
    let account = if network == Network::Instagram {
        ensure!(!token.is_empty(), "Falta «{}»", i.token_label);
        instagram::link(&keys, token)?
    } else {
        let tokens = oauth::authorize(network, &keys, cancel, open)?;
        let account = Account {
            name: name(network, &tokens.access)?,
            user: String::new(),
            token: tokens
                .refresh
                .context("La red no dio un acceso duradero. Vincula otra vez")?,
        };
        remember(network, tokens.access, tokens.lasts);
        account
    };
    save(network, &account)?;
    Ok(account)
}

/// A token that works now, renewed if needed.
pub fn access(network: Network) -> Result<(Account, String)> {
    let mut account =
        get(network).with_context(|| format!("{} no está vinculada", info(network).name))?;
    if network == Network::Instagram {
        let token = account.token.clone();
        return Ok((account, token));
    }
    let mut cache = ACCESS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((token, until)) = cache.get(&network)
        && Instant::now() < *until
    {
        return Ok((account, token.clone()));
    }
    let fresh = oauth::refresh(network, &keys(network), &account.token)?;
    if let Some(token) = fresh.refresh {
        account.token = token;
        save(network, &account)?;
    }
    let until = Instant::now() + fresh.lasts.saturating_sub(Duration::from_secs(120));
    cache.insert(network, (fresh.access.clone(), until));
    Ok((account, fresh.access))
}

/// Forgets the account here and, where the network allows it, cancels the permission.
pub fn unlink(network: Network) -> Result<()> {
    if let Some(account) = get(network) {
        let keys = keys(network);
        let form = |address: &str, fields: Vec<(&str, &str)>| {
            http::json(http::agent().post(http::url(address)).send_form(fields))
        };
        let result = match network {
            Network::YouTube => form(
                "https://oauth2.googleapis.com/revoke",
                vec![("token", &account.token)],
            ),
            Network::X => form(
                "https://api.x.com/2/oauth2/revoke",
                vec![("token", &account.token), ("client_id", &keys.id)],
            ),
            Network::TikTok => access(network).and_then(|(_, token)| {
                form(
                    "https://open.tiktokapis.com/v2/oauth/revoke/",
                    vec![
                        ("client_key", &keys.id),
                        ("client_secret", &keys.secret),
                        ("token", &token),
                    ],
                )
            }),
            Network::Instagram => Ok(Value::Null),
        };
        if let Err(e) = result {
            diagnostics::write(&format!("redes: no se canceló el permiso: {e:#}"));
        }
    }
    ACCESS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&network);
    secrets::delete(&account_entry(network))
}
