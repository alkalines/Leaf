//! `NotificationService`: notification delivery, mail gating, and per-server
//! preferences.

pub mod service;
pub mod settings;

pub use service::NotificationService;
pub use settings::PanelNotificationSettings;
