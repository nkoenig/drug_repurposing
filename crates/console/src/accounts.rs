//! Signing in to a model provider for reading papers (`D-081`).
//!
//! A subscription login (claude.ai, ChatGPT, Gemini) does not let another app
//! call the models; an API key from the provider's developer console does, and
//! is billed to that API account. So "signing in" here is pasting a key, which
//! is checked by listing the models it can use and then kept in the operating
//! system's keychain. It is never written to the config file, the evidence
//! store, a run's recorded inputs or its command line.

use crate::bg::Task;
use dr_sources::reader::{ModelInfo, Provider};

/// Where a key is kept between launches.
pub trait KeyStore: Send {
    fn load(&self, provider: Provider) -> Result<Option<String>, String>;
    fn save(&self, provider: Provider, key: &str) -> Result<(), String>;
    fn forget(&self, provider: Provider) -> Result<(), String>;
}

/// The operating system's keychain.
pub struct SystemKeychain;

/// The keychain entry's service name. One entry per provider.
pub const SERVICE: &str = "dr-console";

impl SystemKeychain {
    fn entry(provider: Provider) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, provider.slug()).map_err(|e| e.to_string())
    }
}

impl KeyStore for SystemKeychain {
    fn load(&self, provider: Provider) -> Result<Option<String>, String> {
        match Self::entry(provider)?.get_password() {
            Ok(k) => Ok(Some(k)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn save(&self, provider: Provider, key: &str) -> Result<(), String> {
        Self::entry(provider)?
            .set_password(key)
            .map_err(|e| e.to_string())
    }

    fn forget(&self, provider: Provider) -> Result<(), String> {
        match Self::entry(provider)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Keys held in memory only, for tests.
#[derive(Default)]
pub struct MemoryKeys(std::sync::Mutex<std::collections::BTreeMap<Provider, String>>);

impl KeyStore for MemoryKeys {
    fn load(&self, provider: Provider) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(&provider).cloned())
    }
    fn save(&self, provider: Provider, key: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(provider, key.to_string());
        Ok(())
    }
    fn forget(&self, provider: Provider) -> Result<(), String> {
        self.0.lock().unwrap().remove(&provider);
        Ok(())
    }
}

/// How a signed-in key is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyHome {
    /// In the keychain: it survives a restart.
    Keychain,
    /// The keychain refused it, so it lasts until the app closes.
    ThisSession,
}

/// Lists a provider's models with a key; the network call in production, a
/// canned answer in tests.
pub type ModelLister = std::sync::Arc<
    dyn Fn(
            Provider,
            String,
        )
            -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<ModelInfo>, String>>>>
        + Send
        + Sync,
>;

pub fn network_lister() -> ModelLister {
    std::sync::Arc::new(|p, k| {
        Box::pin(async move { dr_sources::reader::list_models(p, &k).await })
    })
}

/// A model list being fetched, and the key being checked by it, if any.
type Pending = (Task<Result<Vec<ModelInfo>, String>>, Option<String>);

/// One provider's sign-in state.
pub struct Account {
    pub provider: Provider,
    key: Option<String>,
    pub home: Option<KeyHome>,
    /// The key field, cleared once a key is accepted.
    pub typed: String,
    /// The models the key can use, once listed.
    pub models: Option<Vec<ModelInfo>>,
    /// A key being checked (on sign-in) or a model list being fetched.
    pending: Option<Pending>,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl std::fmt::Debug for Account {
    /// Never prints the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("provider", &self.provider)
            .field("signed_in", &self.key.is_some())
            .field("home", &self.home)
            .finish()
    }
}

impl Account {
    pub fn is_signed_in(&self) -> bool {
        self.key.is_some()
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    pub fn is_checking(&self) -> bool {
        self.pending.is_some()
    }
}

/// Every provider's account.
pub struct Accounts {
    pub accounts: Vec<Account>,
    store: Box<dyn KeyStore>,
    lister: ModelLister,
}

impl Accounts {
    /// Read whatever keys the store holds. A keychain that cannot be read is
    /// reported on that provider, not treated as signed out silently.
    pub fn new(store: Box<dyn KeyStore>, lister: ModelLister) -> Self {
        let accounts = Provider::ALL
            .into_iter()
            .map(|provider| {
                let (key, error) = match store.load(provider) {
                    Ok(k) => (k, None),
                    Err(e) => (None, Some(format!("The keychain could not be read: {e}"))),
                };
                Account {
                    provider,
                    home: key.as_ref().map(|_| KeyHome::Keychain),
                    key,
                    typed: String::new(),
                    models: None,
                    pending: None,
                    error,
                    notice: None,
                }
            })
            .collect();
        Self {
            accounts,
            store,
            lister,
        }
    }

    pub fn get(&self, provider: Provider) -> &Account {
        self.accounts
            .iter()
            .find(|a| a.provider == provider)
            .expect("every provider has an account")
    }

    fn get_mut(&mut self, provider: Provider) -> &mut Account {
        self.accounts
            .iter_mut()
            .find(|a| a.provider == provider)
            .expect("every provider has an account")
    }

    pub fn key(&self, provider: Provider) -> Option<&str> {
        self.get(provider).key()
    }

    /// Check the typed key by listing its models. It is kept only if the
    /// provider accepts it.
    pub fn sign_in(&mut self, provider: Provider, ctx: &egui::Context) {
        let lister = self.lister.clone();
        let a = self.get_mut(provider);
        let key = a.typed.trim().to_string();
        if key.is_empty() {
            a.error = Some("Paste an API key first.".into());
            return;
        }
        a.error = None;
        a.notice = None;
        let k = key.clone();
        a.pending = Some((Task::spawn(ctx, move || lister(provider, k)), Some(key)));
    }

    /// List the models of a key already held, once.
    pub fn ensure_models(&mut self, provider: Provider, ctx: &egui::Context) {
        let lister = self.lister.clone();
        let a = self.get_mut(provider);
        if a.models.is_some() || a.pending.is_some() {
            return;
        }
        let Some(key) = a.key.clone() else { return };
        a.pending = Some((Task::spawn(ctx, move || lister(provider, key)), None));
    }

    /// Forget the key here and in the keychain.
    pub fn sign_out(&mut self, provider: Provider) {
        let result = self.store.forget(provider);
        let a = self.get_mut(provider);
        a.key = None;
        a.home = None;
        a.models = None;
        a.pending = None;
        a.typed.clear();
        a.notice = None;
        a.error = result
            .err()
            .map(|e| format!("Signed out here, but the keychain entry could not be removed: {e}"));
    }

    /// Take finished checks. Call every frame.
    pub fn poll(&mut self) {
        for i in 0..self.accounts.len() {
            let provider = self.accounts[i].provider;
            let Some((task, _)) = &mut self.accounts[i].pending else {
                continue;
            };
            let Some(result) = task.take() else { continue };
            let (_, new_key) = self.accounts[i].pending.take().expect("checked above");
            match (result, new_key) {
                (Ok(models), Some(key)) => {
                    let saved = self.store.save(provider, &key);
                    let a = &mut self.accounts[i];
                    a.key = Some(key);
                    a.typed.clear();
                    a.models = Some(models);
                    match saved {
                        Ok(()) => a.home = Some(KeyHome::Keychain),
                        Err(e) => {
                            a.home = Some(KeyHome::ThisSession);
                            a.notice = Some(format!(
                                "Signed in for this session only: the keychain refused the key ({e})."
                            ));
                        }
                    }
                }
                (Ok(models), None) => self.accounts[i].models = Some(models),
                (Err(e), Some(_)) => {
                    self.accounts[i].error = Some(format!("Not signed in. {e}"));
                }
                (Err(e), None) => {
                    self.accounts[i].error = Some(format!("The model list could not be read. {e}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "touches the real keychain of the machine running it"]
    fn the_system_keychain_keeps_and_forgets_a_key() {
        let k = SystemKeychain;
        k.save(Provider::Google, "dr-console-test-key").unwrap();
        assert_eq!(
            k.load(Provider::Google).unwrap().as_deref(),
            Some("dr-console-test-key")
        );
        k.forget(Provider::Google).unwrap();
        assert_eq!(k.load(Provider::Google).unwrap(), None);
    }

    #[test]
    fn an_account_never_prints_its_key() {
        let keys = MemoryKeys::default();
        keys.save(Provider::OpenAi, "sk-secret").unwrap();
        let a = Accounts::new(Box::new(keys), network_lister());
        let shown = format!("{:?}", a.get(Provider::OpenAi));
        assert!(!shown.contains("sk-secret"), "{shown}");
        assert!(shown.contains("signed_in: true"));
    }
}
