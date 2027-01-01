//! The desktop's keyring, through the freedesktop Secret Service API.
//!
//! The session is the "plain" algorithm: the secret crosses the session bus
//! unencrypted. That bus is private to your login, and it's what most
//! clients do; the keyring itself stores it encrypted.

use std::collections::HashMap;
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::{Keyring, Result, SecretError};

const BUS_NAME: &str = "org.freedesktop.secrets";
const APP: &str = "patinaplayer";

/// A keyring that answers on this bus.
pub(super) struct SecretService(Connection);

impl SecretService {
    /// None if there's none on it.
    pub(super) fn on(bus: Connection) -> Option<Self> {
        has_service(&bus).then_some(Self(bus))
    }
}

impl Keyring for SecretService {
    fn get(&self, server: &str, user: &str) -> Result<Option<String>> {
        keyring_get(&self.0, server, user)
    }
    fn set(&self, server: &str, user: &str, secret: &str) -> Result<()> {
        keyring_set(&self.0, server, user, secret)
    }
    fn delete(&self, server: &str, user: &str) -> Result<()> {
        keyring_delete(&self.0, server, user)
    }
}

impl From<zbus::Error> for SecretError {
    fn from(e: zbus::Error) -> Self {
        SecretError::Keyring(e.to_string())
    }
}

impl From<zbus::fdo::Error> for SecretError {
    fn from(e: zbus::fdo::Error) -> Self {
        SecretError::Keyring(e.to_string())
    }
}

/// (session, parameters, value, content type)
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Service",
    default_service = "org.freedesktop.secrets",
    default_path = "/org/freedesktop/secrets"
)]
trait Service {
    fn open_session(
        &self,
        algorithm: &str,
        input: &Value<'_>,
    ) -> zbus::Result<(OwnedValue, OwnedObjectPath)>;
    fn search_items(
        &self,
        attributes: HashMap<&str, &str>,
    ) -> zbus::Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)>;
    fn unlock(
        &self,
        objects: &[OwnedObjectPath],
    ) -> zbus::Result<(Vec<OwnedObjectPath>, OwnedObjectPath)>;
    fn get_secrets(
        &self,
        items: &[OwnedObjectPath],
        session: &OwnedObjectPath,
    ) -> zbus::Result<HashMap<OwnedObjectPath, Secret>>;
    fn read_alias(&self, name: &str) -> zbus::Result<OwnedObjectPath>;
    fn create_collection(
        &self,
        properties: HashMap<&str, Value<'_>>,
        alias: &str,
    ) -> zbus::Result<(OwnedObjectPath, OwnedObjectPath)>;
}

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Collection",
    default_service = "org.freedesktop.secrets"
)]
trait Collection {
    fn create_item(
        &self,
        properties: HashMap<&str, Value<'_>>,
        secret: &Secret,
        replace: bool,
    ) -> zbus::Result<(OwnedObjectPath, OwnedObjectPath)>;
}

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Item",
    default_service = "org.freedesktop.secrets"
)]
trait Item {
    fn delete(&self) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Prompt",
    default_service = "org.freedesktop.secrets"
)]
trait Prompt {
    fn prompt(&self, window_id: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    fn completed(&self, dismissed: bool, result: Value<'_>) -> zbus::Result<()>;
}

fn has_service(c: &Connection) -> bool {
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(c) else {
        return false;
    };
    let Ok(name) = zbus::names::BusName::try_from(BUS_NAME) else {
        return false;
    };
    if dbus.name_has_owner(name.clone()).unwrap_or(false) {
        return true;
    }
    // Not running yet, but the bus can start it (GNOME Keyring, ksecretd).
    dbus.list_activatable_names()
        .map(|names| names.iter().any(|n| n.as_str() == BUS_NAME))
        .unwrap_or(false)
}

fn attrs<'a>(server: &'a str, user: &'a str) -> HashMap<&'a str, &'a str> {
    HashMap::from([("application", APP), ("server", server), ("user", user)])
}

/// Run a prompt (an unlock dialog) and wait for the user. True if they
/// went through with it.
fn run_prompt(c: &Connection, path: &OwnedObjectPath) -> Result<bool> {
    if path.as_str() == "/" {
        return Ok(true);
    }
    let prompt = PromptProxyBlocking::builder(c)
        .path(path.clone())?
        .build()?;
    let mut done = prompt.receive_completed()?;
    prompt.prompt("")?;
    // The user may take a while to type a wallet password.
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        if let Some(sig) = done.next() {
            let dismissed = sig.args().map(|a| a.dismissed).unwrap_or(true);
            let _ = tx.send(dismissed);
        }
    });
    match rx.recv_timeout(Duration::from_secs(120)) {
        Ok(false) => Ok(true),
        Ok(true) => Err(SecretError::Dismissed),
        Err(_) => Err(SecretError::Keyring(
            "no answer from the unlock prompt".into(),
        )),
    }
}

fn unlock(svc: &ServiceProxyBlocking, c: &Connection, paths: &[OwnedObjectPath]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let (_, prompt) = svc.unlock(paths)?;
    if run_prompt(c, &prompt)? {
        Ok(())
    } else {
        Err(SecretError::Dismissed)
    }
}

fn keyring_get(c: &Connection, server: &str, user: &str) -> Result<Option<String>> {
    let svc = ServiceProxyBlocking::new(c)?;
    let (unlocked, locked) = svc.search_items(attrs(server, user))?;
    let mut items = unlocked;
    if items.is_empty() && !locked.is_empty() {
        unlock(&svc, c, &locked)?;
        items = locked;
    }
    let Some(item) = items.into_iter().next() else {
        return Ok(None);
    };
    let (_, session) = svc.open_session("plain", &Value::from(""))?;
    let secrets = svc.get_secrets(std::slice::from_ref(&item), &session)?;
    Ok(secrets
        .get(&item)
        .map(|(_, _, value, _)| String::from_utf8_lossy(value).into_owned()))
}

fn default_collection(svc: &ServiceProxyBlocking, c: &Connection) -> Result<OwnedObjectPath> {
    let path = svc.read_alias("default")?;
    if path.as_str() != "/" {
        return Ok(path);
    }
    // No default collection yet (a fresh keyring): ask for one.
    let props = HashMap::from([(
        "org.freedesktop.Secret.Collection.Label",
        Value::from("Login"),
    )]);
    let (path, prompt) = svc.create_collection(props, "default")?;
    if path.as_str() != "/" {
        return Ok(path);
    }
    run_prompt(c, &prompt)?;
    let path = svc.read_alias("default")?;
    if path.as_str() == "/" {
        return Err(SecretError::Keyring(
            "there is no keyring to save to".into(),
        ));
    }
    Ok(path)
}

fn keyring_set(c: &Connection, server: &str, user: &str, secret: &str) -> Result<()> {
    let svc = ServiceProxyBlocking::new(c)?;
    let coll_path = default_collection(&svc, c)?;
    unlock(&svc, c, std::slice::from_ref(&coll_path))?;
    let (_, session) = svc.open_session("plain", &Value::from(""))?;
    let coll = CollectionProxyBlocking::builder(c)
        .path(coll_path)?
        .build()?;
    let attributes: HashMap<String, String> = attrs(server, user)
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let props = HashMap::from([
        (
            "org.freedesktop.Secret.Item.Label",
            Value::from(format!("PatinaPlayer: {user} on {server}")),
        ),
        (
            "org.freedesktop.Secret.Item.Attributes",
            Value::from(attributes),
        ),
    ]);
    let s: Secret = (
        session,
        Vec::new(),
        secret.as_bytes().to_vec(),
        "text/plain".into(),
    );
    let (item, prompt) = coll.create_item(props, &s, true)?;
    if item.as_str() == "/" && !run_prompt(c, &prompt)? {
        return Err(SecretError::Dismissed);
    }
    Ok(())
}

fn keyring_delete(c: &Connection, server: &str, user: &str) -> Result<()> {
    let svc = ServiceProxyBlocking::new(c)?;
    let (unlocked, locked) = svc.search_items(attrs(server, user))?;
    unlock(&svc, c, &locked)?;
    for path in unlocked.into_iter().chain(locked) {
        let item = ItemProxyBlocking::builder(c).path(path)?.build()?;
        let prompt = item.delete()?;
        run_prompt(c, &prompt)?;
    }
    Ok(())
}
