//! What Tars uses of Windows outside its own windows.
//!
//! Nothing here sends anything over the network. Everything runs on threads of
//! its own, so no call waits for Windows.

mod keys;
#[cfg(windows)]
mod spelling;
#[cfg(windows)]
mod tray;

pub use keys::{Keys, UnknownKeys};
#[cfg(windows)]
pub use spelling::SpellChecker;
#[cfg(windows)]
pub use tray::{Tray, TrayError, TrayEvent, show_running};
