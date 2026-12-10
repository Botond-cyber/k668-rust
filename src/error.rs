use std::path::PathBuf;

/// Everything that can go wrong while talking to the keyboard.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// No K668 is plugged in (no hidraw node with USB ID `258a:0049` and the vendor interface).
    #[error("Redragon K668 (258a:0049) not found")]
    NotFound,
    /// The keyboard went away while it was in use.
    #[error("the keyboard was disconnected")]
    Disconnected,
    /// The hidraw node exists but can't be opened. Usually the udev rule isn't installed.
    #[error("no permission to open {0}; install udev/70-redragon-k668.rules and replug the keyboard")]
    Permission(PathBuf),
    /// The device has the right USB ID but a different firmware signature, so it's another keyboard.
    #[error("unexpected device signature {0:02x?}; refusing to talk to a different 258a:0049 keyboard")]
    WrongDevice([u8; 4]),
    /// The keyboard answered with something unexpected.
    #[error("bad reply from the keyboard: {0}")]
    Protocol(String),
    /// An argument was out of range or couldn't be parsed.
    #[error("{0}")]
    Invalid(String),
    /// An operating-system I/O error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A backup file couldn't be (de)serialized.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// True for errors that mean the device handle is unusable and should be reopened.
    #[must_use]
    pub fn is_connection_lost(&self) -> bool {
        match self {
            Error::Disconnected | Error::NotFound => true,
            // ENODEV / EPIPE / ESHUTDOWN are what hidraw returns after an unplug.
            Error::Io(e) => matches!(e.raw_os_error(), Some(libc::ENODEV | libc::EPIPE | libc::ESHUTDOWN | libc::EIO)),
            _ => false,
        }
    }
}

/// `Result` with [`Error`] as the default error type.
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(msg.into()))
}

/// Errors serialize as their message, so they can be returned straight from a Tauri command.
impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
