//! Passphrase handling.
//!
//! The telemetry passphrase is a secret (telemetry-service.md, "Passphrase").
//! [`Passphrase`] never implements `Display`, and its `Debug` output is redacted.
//! Nothing in this crate logs, serializes or writes a passphrase to disk.

use std::fmt;
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

/// Maximum passphrase length accepted by the game (telemetry-service.md: up to 128
/// printable ASCII characters, no space at either end).
pub const PASSPHRASE_MAX: usize = 128;

/// Environment variable used only for development/testing overrides.
pub const ENV_VAR: &str = "SC_TELEMETRY_PASSPHRASE";

/// A telemetry passphrase held in zeroizing memory.
#[derive(Clone)]
pub struct Passphrase(Zeroizing<String>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassphraseError {
    Empty,
    TooLong,
    NotPrintableAscii,
    Store(String),
}

impl fmt::Display for PassphraseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "telemetry passphrase is empty"),
            Self::TooLong => write!(f, "telemetry passphrase is longer than {PASSPHRASE_MAX} characters"),
            Self::NotPrintableAscii => {
                write!(f, "telemetry passphrase must be printable ASCII")
            }
            Self::Store(e) => write!(f, "credential store error: {e}"),
        }
    }
}
impl std::error::Error for PassphraseError {}

impl Passphrase {
    /// Validate and wrap. Leading/trailing whitespace is trimmed, matching the SDK's
    /// `Passphrase::parse` behaviour described in rust-crates.md.
    pub fn parse(input: &str) -> Result<Self, PassphraseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(PassphraseError::Empty);
        }
        if trimmed.len() > PASSPHRASE_MAX {
            return Err(PassphraseError::TooLong);
        }
        if !trimmed.bytes().all(|b| (0x21..=0x7e).contains(&b) || b == b' ') {
            return Err(PassphraseError::NotPrintableAscii);
        }
        Ok(Self(Zeroizing::new(trimmed.to_owned())))
    }

    /// Expose the secret only to build the `authorization` metadata value.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Passphrase([redacted])")
    }
}

/// Source of the passphrase. Implementations must never log the value.
pub trait PassphraseProvider: Send + Sync {
    fn load(&self) -> Result<Option<Passphrase>, PassphraseError>;
    /// Short, secret-free name for status display.
    fn kind(&self) -> &'static str;
}

/// (a) In-memory, session-only entry. Cleared (and zeroized) on drop or `clear()`.
#[derive(Default, Clone)]
pub struct SessionPassphrase {
    inner: Arc<Mutex<Option<Passphrase>>>,
}

impl SessionPassphrase {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set(&self, value: &str) -> Result<(), PassphraseError> {
        let p = Passphrase::parse(value)?;
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
        Ok(())
    }
    pub fn clear(&self) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl fmt::Debug for SessionPassphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let set = self.inner.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        write!(f, "SessionPassphrase {{ set: {set} }}")
    }
}

impl PassphraseProvider for SessionPassphrase {
    fn load(&self) -> Result<Option<Passphrase>, PassphraseError> {
        Ok(self.inner.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }
    fn kind(&self) -> &'static str {
        "session"
    }
}

/// (b) OS credential store abstraction. On Windows the production adapter targets
/// Windows Credential Manager (e.g. the `keyring` crate with its default Windows
/// backend). The prototype ships the interface plus an in-memory fake for tests;
/// it never writes plaintext to a file.
pub trait CredentialStore: Send + Sync {
    fn read(&self, service: &str, account: &str) -> Result<Option<String>, String>;
    fn write(&self, service: &str, account: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, service: &str, account: &str) -> Result<(), String>;
}

pub const CREDENTIAL_SERVICE: &str = "sc-bookmarks/telemetry";
pub const CREDENTIAL_ACCOUNT: &str = "game-telemetry-passphrase";

pub struct OsCredentialPassphrase {
    store: Arc<dyn CredentialStore>,
    service: String,
    account: String,
}

impl OsCredentialPassphrase {
    pub fn new(store: Arc<dyn CredentialStore>) -> Self {
        Self {
            store,
            service: CREDENTIAL_SERVICE.into(),
            account: CREDENTIAL_ACCOUNT.into(),
        }
    }
    pub fn save(&self, value: &str) -> Result<(), PassphraseError> {
        let p = Passphrase::parse(value)?;
        self.store
            .write(&self.service, &self.account, p.expose())
            .map_err(PassphraseError::Store)
    }
    pub fn forget(&self) -> Result<(), PassphraseError> {
        self.store
            .delete(&self.service, &self.account)
            .map_err(PassphraseError::Store)
    }
}

impl fmt::Debug for OsCredentialPassphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OsCredentialPassphrase {{ service: {:?} }}", self.service)
    }
}

impl PassphraseProvider for OsCredentialPassphrase {
    fn load(&self) -> Result<Option<Passphrase>, PassphraseError> {
        match self
            .store
            .read(&self.service, &self.account)
            .map_err(PassphraseError::Store)?
        {
            Some(v) => Passphrase::parse(&v).map(Some),
            None => Ok(None),
        }
    }
    fn kind(&self) -> &'static str {
        "os-credential-store"
    }
}

/// In-memory fake credential store for tests and non-Windows development.
#[derive(Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<std::collections::HashMap<(String, String), Zeroizing<String>>>,
}

impl CredentialStore for MemoryCredentialStore {
    fn read(&self, service: &str, account: &str) -> Result<Option<String>, String> {
        Ok(self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(service.into(), account.into()))
            .map(|v| v.to_string()))
    }
    fn write(&self, service: &str, account: &str, secret: &str) -> Result<(), String> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((service.into(), account.into()), Zeroizing::new(secret.into()));
        Ok(())
    }
    fn delete(&self, service: &str, account: &str) -> Result<(), String> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(service.into(), account.into()));
        Ok(())
    }
}

/// (c) Environment variable override for development/testing.
#[derive(Debug, Default)]
pub struct EnvPassphrase;

impl PassphraseProvider for EnvPassphrase {
    fn load(&self) -> Result<Option<Passphrase>, PassphraseError> {
        match std::env::var(ENV_VAR) {
            Ok(v) if !v.trim().is_empty() => Passphrase::parse(&v).map(Some),
            _ => Ok(None),
        }
    }
    fn kind(&self) -> &'static str {
        "env"
    }
}

/// Tries providers in order and returns the first passphrase found.
pub struct ChainedPassphrase {
    providers: Vec<Arc<dyn PassphraseProvider>>,
}

impl ChainedPassphrase {
    /// Default order: explicit session entry, then OS credential store, then env override.
    pub fn new(providers: Vec<Arc<dyn PassphraseProvider>>) -> Self {
        Self { providers }
    }
}

impl fmt::Debug for ChainedPassphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kinds: Vec<_> = self.providers.iter().map(|p| p.kind()).collect();
        write!(f, "ChainedPassphrase {kinds:?}")
    }
}

impl PassphraseProvider for ChainedPassphrase {
    fn load(&self) -> Result<Option<Passphrase>, PassphraseError> {
        for p in &self.providers {
            if let Some(found) = p.load()? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }
    fn kind(&self) -> &'static str {
        "chained"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "Sup3rSecret-Passphrase";

    #[test]
    fn debug_never_leaks_secret() {
        let p = Passphrase::parse(SECRET).unwrap();
        let dbg = format!("{p:?}");
        assert!(!dbg.contains(SECRET));
        assert!(dbg.contains("redacted"));

        let s = SessionPassphrase::new();
        s.set(SECRET).unwrap();
        assert!(!format!("{s:?}").contains(SECRET));
        assert!(!format!("{:?}", s.load().unwrap()).contains(SECRET));

        let store = Arc::new(MemoryCredentialStore::default());
        let os = OsCredentialPassphrase::new(store);
        os.save(SECRET).unwrap();
        assert!(!format!("{os:?}").contains(SECRET));
        assert!(!format!("{:?}", os.load().unwrap()).contains(SECRET));

        let chain = ChainedPassphrase::new(vec![Arc::new(s)]);
        assert!(!format!("{chain:?}").contains(SECRET));
    }

    #[test]
    fn validation_rules() {
        assert_eq!(Passphrase::parse("   ").unwrap_err(), PassphraseError::Empty);
        assert_eq!(
            Passphrase::parse(&"a".repeat(PASSPHRASE_MAX + 1)).unwrap_err(),
            PassphraseError::TooLong
        );
        assert_eq!(
            Passphrase::parse("bad\u{00e9}").unwrap_err(),
            PassphraseError::NotPrintableAscii
        );
        assert_eq!(Passphrase::parse("  ok pass  ").unwrap().expose(), "ok pass");
    }

    #[test]
    fn errors_do_not_echo_input() {
        let long = "Z".repeat(200);
        let e = Passphrase::parse(&long).unwrap_err();
        assert!(!format!("{e} {e:?}").contains("ZZZZ"));
    }

    #[test]
    fn session_clear_and_chain_precedence() {
        let session = Arc::new(SessionPassphrase::new());
        let store = Arc::new(MemoryCredentialStore::default());
        let os = Arc::new(OsCredentialPassphrase::new(store));
        os.save("from-store").unwrap();
        let chain = ChainedPassphrase::new(vec![session.clone(), os.clone()]);
        assert_eq!(chain.load().unwrap().unwrap().expose(), "from-store");
        session.set("from-session").unwrap();
        assert_eq!(chain.load().unwrap().unwrap().expose(), "from-session");
        session.clear();
        assert_eq!(chain.load().unwrap().unwrap().expose(), "from-store");
        os.forget().unwrap();
        assert!(chain.load().unwrap().is_none());
    }

    #[test]
    fn env_override() {
        // Single-threaded within this test; no other test reads ENV_VAR.
        std::env::set_var(ENV_VAR, "env-secret");
        let p = EnvPassphrase.load().unwrap().unwrap();
        assert_eq!(p.expose(), "env-secret");
        assert!(!format!("{p:?}").contains("env-secret"));
        std::env::remove_var(ENV_VAR);
        assert!(EnvPassphrase.load().unwrap().is_none());
    }
}
