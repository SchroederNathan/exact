//! The secrets that the module keeps with `exact:secrets`.
use exact_secrets::{LeasedBackend, SecretError};
use exact_service_secrets::{leased::LeasedSecretStore, SecretStore};
use std::sync::Mutex;

type Open<S> = Box<dyn FnMut() -> Result<S, SecretError> + Send>;

/// The records of a leased store, by the names of `secret.keep`.
pub struct Kept<S>(Mutex<(Open<S>, Option<LeasedSecretStore<S>>)>);

impl<S: LeasedBackend> Kept<S> {
    /// The store opens for the first secret. One that does not open is tried again for the next.
    pub fn new(open: impl FnMut() -> Result<S, SecretError> + Send + 'static) -> Self {
        Self(Mutex::new((Box::new(open), None)))
    }

    fn with<T>(
        &self,
        run: impl FnOnce(&dyn SecretStore) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (open, store) = &mut *held;
        run(match store {
            Some(store) => store,
            none => none.insert(LeasedSecretStore::new(open().map_err(|e| e.to_string())?)),
        })
    }
}

impl<S: LeasedBackend> SecretStore for Kept<S> {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        self.with(|store| store.read(name))
    }

    fn write(
        &self,
        name: &str,
        seen: Option<Option<&str>>,
        value: Option<&str>,
    ) -> Result<bool, String> {
        self.with(|store| store.write(name, seen, value))
    }
}
