use std::sync::{Arc, Mutex, PoisonError};

use crate::device::{find, K668};
use crate::error::Result;

/// A lazily opened, auto-reconnecting keyboard handle for long-running apps (GUIs, Tauri, daemons).
///
/// It opens the keyboard on first use. When a call fails because the keyboard was unplugged
/// ([`crate::Error::is_connection_lost`]), it drops the handle and reopens it on the next call.
/// `Connection` is `Send + Sync` and `Default`, so it can go straight into Tauri state.
///
/// ```no_run
/// let conn = k668::Connection::new();
/// let effect = conn.with(|kb| kb.lighting())?.effect;
/// # Ok::<(), k668::Error>(())
/// ```
#[derive(Debug, Default)]
pub struct Connection {
    inner: Mutex<Option<Arc<K668>>>,
}

impl Connection {
    /// A connection that isn't open yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The open keyboard, opening it if needed.
    ///
    /// # Errors
    /// As for [`K668::open`].
    pub fn get(&self) -> Result<Arc<K668>> {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(k) = g.as_ref() {
            return Ok(Arc::clone(k));
        }
        let k = Arc::new(K668::open()?);
        *g = Some(Arc::clone(&k));
        Ok(k)
    }

    /// Run `f` with the keyboard, dropping the handle if the call shows the keyboard is gone.
    ///
    /// # Errors
    /// Errors from opening the keyboard or from `f`.
    pub fn with<T>(&self, f: impl FnOnce(&K668) -> Result<T>) -> Result<T> {
        let k = self.get()?;
        let r = f(&k);
        if r.as_ref().is_err_and(crate::Error::is_connection_lost) {
            self.disconnect();
        }
        r
    }

    /// Forget the current handle. The next call reopens the keyboard.
    pub fn disconnect(&self) {
        *self.inner.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// True if a keyboard is plugged in (doesn't open it).
    #[must_use]
    pub fn is_plugged_in(&self) -> bool {
        find().is_some()
    }
}
