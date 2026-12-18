//! Notification events, per-server preferences, and the delivery ports.

pub mod event;
#[cfg(feature = "fakes")]
pub mod fakes;
pub mod ports;
pub mod preference;

pub use event::{NotificationEvent, NotificationKind};
pub use ports::{NotificationPreferenceRepository, NotificationSettings, Notifier};
pub use preference::NotificationPreference;
