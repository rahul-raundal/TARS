//! What Tars uses of Windows outside its own windows.
//!
//! Nothing here sends anything over the network. The tray and the spell checker
//! run on threads of their own. Only the calls for secrets wait for Windows.

#[cfg(windows)]
mod credentials;
mod keys;
#[cfg(windows)]
mod spelling;
#[cfg(windows)]
mod tray;

#[cfg(windows)]
pub use credentials::{CredentialError, delete_secret, read_secret, save_secret};
pub use keys::{Keys, UnknownKeys};
#[cfg(windows)]
pub use spelling::SpellChecker;
#[cfg(windows)]
pub use tray::{Tray, TrayError, TrayEvent, show_running};
