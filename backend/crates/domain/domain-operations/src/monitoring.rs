//! Audit logs, monitoring samples, and system alerts.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::task::{AlertId, AuditLogId, MonitoringSampleId};

/// The log category an entry belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditLogKind {
    /// Administrator actions.
    Admin,
    /// Server operations.
    Server,
    /// User operations.
    User,
    /// Login attempts.
    Login,
    /// IP allocation, release, and change.
    Ip,
    /// API calls authenticated with credentials.
    Api,
}

impl AuditLogKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 6] {
        [
            Self::Admin,
            Self::Server,
            Self::User,
            Self::Login,
            Self::Ip,
            Self::Api,
        ]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Server => "server",
            Self::User => "user",
            Self::Login => "login",
            Self::Ip => "ip",
            Self::Api => "api",
        }
    }
}

/// An append-only audit record.
///
/// Entries are never updated: a correction is a new entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLogEntry {
    id: AuditLogId,
    kind: AuditLogKind,
    actor: Option<UserId>,
    action: String,
    subject: Option<String>,
    parameters: serde_json::Value,
    result: String,
    success: bool,
    address: Option<String>,
    at: jiff::Timestamp,
}

impl AuditLogEntry {
    /// Build a log entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the action is blank.
    #[expect(
        clippy::too_many_arguments,
        reason = "an audit entry carries the full record as one value"
    )]
    pub fn new(
        id: AuditLogId,
        kind: AuditLogKind,
        actor: Option<UserId>,
        action: String,
        subject: Option<String>,
        parameters: serde_json::Value,
        success: bool,
        at: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        if action.trim().is_empty() {
            return Err(DomainError::validation("action", "blank"));
        }

        Ok(Self {
            id,
            kind,
            actor,
            action,
            subject,
            parameters,
            result: if success {
                "ok".to_owned()
            } else {
                "failed".to_owned()
            },
            success,
            address: None,
            at,
        })
    }

    /// The entry identifier.
    #[must_use]
    pub fn id(&self) -> AuditLogId {
        self.id
    }

    /// The log category.
    #[must_use]
    pub fn kind(&self) -> AuditLogKind {
        self.kind
    }

    /// The actor, when a user performed it.
    #[must_use]
    pub fn actor(&self) -> Option<UserId> {
        self.actor
    }

    /// The action name.
    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }

    /// The subject the action targeted.
    #[must_use]
    pub fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }

    /// The parameters passed to the action.
    #[must_use]
    pub fn parameters(&self) -> &serde_json::Value {
        &self.parameters
    }

    /// The outcome text.
    #[must_use]
    pub fn result(&self) -> &str {
        &self.result
    }

    /// Whether the action succeeded.
    #[must_use]
    pub fn is_success(&self) -> bool {
        self.success
    }

    /// The client address, when recorded.
    #[must_use]
    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    /// When the entry was recorded.
    #[must_use]
    pub fn at(&self) -> jiff::Timestamp {
        self.at
    }

    /// Record the client address.
    pub fn set_address(&mut self, address: Option<String>) {
        self.address = address;
    }

    /// Set the result text, such as the error of a failed login.
    pub fn set_result(&mut self, result: String) {
        self.result = result;
    }
}

/// A filter over audit log entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditLogFilter {
    /// Only entries of this kind.
    pub kind: Option<AuditLogKind>,
    /// Only entries by this actor.
    pub actor: Option<UserId>,
    /// Only entries with this action.
    pub action: Option<String>,
    /// Only entries for this subject.
    pub subject: Option<String>,
    /// Only entries at or after this instant.
    pub from: Option<jiff::Timestamp>,
    /// Only entries at or before this instant.
    pub to: Option<jiff::Timestamp>,
}

impl AuditLogFilter {
    /// Whether an entry matches the filter.
    #[must_use]
    pub fn matches(&self, entry: &AuditLogEntry) -> bool {
        self.kind.is_none_or(|kind| entry.kind() == kind)
            && self.actor.is_none_or(|actor| entry.actor() == Some(actor))
            && self
                .action
                .as_deref()
                .is_none_or(|action| entry.action() == action)
            && self
                .subject
                .as_deref()
                .is_none_or(|subject| entry.subject() == Some(subject))
            && self.from.is_none_or(|from| entry.at() >= from)
            && self.to.is_none_or(|to| entry.at() <= to)
    }
}

/// One monitoring time-series sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitoringSample {
    id: MonitoringSampleId,
    node_id: Option<NodeId>,
    server_id: Option<ServerId>,
    metric: String,
    value: f64,
    at: jiff::Timestamp,
}

impl MonitoringSample {
    /// Build a sample for a node or a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the metric is blank or the
    /// value is not finite.
    pub fn new(
        id: MonitoringSampleId,
        node_id: Option<NodeId>,
        server_id: Option<ServerId>,
        metric: String,
        value: f64,
        at: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        if metric.trim().is_empty() {
            return Err(DomainError::validation("metric", "blank"));
        }
        if !value.is_finite() {
            return Err(DomainError::validation("value", "not finite"));
        }

        Ok(Self {
            id,
            node_id,
            server_id,
            metric,
            value,
            at,
        })
    }

    /// The sample identifier.
    #[must_use]
    pub fn id(&self) -> MonitoringSampleId {
        self.id
    }

    /// The node the sample describes, when any.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        self.node_id
    }

    /// The server the sample describes, when any.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// The metric name (`cpu`, `memory`, `disk`, `bandwidth`, `load`).
    #[must_use]
    pub fn metric(&self) -> &str {
        &self.metric
    }

    /// The metric value.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }

    /// When the sample was taken.
    #[must_use]
    pub fn at(&self) -> jiff::Timestamp {
        self.at
    }
}

/// The kind of system alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// A node stopped reporting.
    NodeOffline,
    /// Disk usage crossed a threshold.
    DiskUsage,
    /// CPU usage crossed a threshold.
    CpuUsage,
    /// A RAID array degraded.
    RaidDegraded,
    /// A physical disk reported SMART failure.
    SmartFailure,
    /// A server exceeded its bandwidth limit.
    BandwidthOveruse,
    /// A server's CPU exceeded its auto-suspend threshold.
    CpuAutoSuspend,
}

impl AlertKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 7] {
        [
            Self::NodeOffline,
            Self::DiskUsage,
            Self::CpuUsage,
            Self::RaidDegraded,
            Self::SmartFailure,
            Self::BandwidthOveruse,
            Self::CpuAutoSuspend,
        ]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NodeOffline => "node_offline",
            Self::DiskUsage => "disk_usage",
            Self::CpuUsage => "cpu_usage",
            Self::RaidDegraded => "raid_degraded",
            Self::SmartFailure => "smart_failure",
            Self::BandwidthOveruse => "bandwidth_overuse",
            Self::CpuAutoSuspend => "cpu_auto_suspend",
        }
    }
}

/// How urgent an alert is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    /// Informational.
    Info,
    /// Needs attention.
    Warning,
    /// Needs immediate action.
    Critical,
}

/// A system alert raised by the monitoring loop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    id: AlertId,
    kind: AlertKind,
    severity: AlertSeverity,
    node_id: Option<NodeId>,
    server_id: Option<ServerId>,
    message: String,
    raised_at: jiff::Timestamp,
    acknowledged_by: Option<UserId>,
    acknowledged_at: Option<jiff::Timestamp>,
}

impl Alert {
    /// Raise a new active alert.
    #[must_use]
    pub fn raise(
        id: AlertId,
        kind: AlertKind,
        severity: AlertSeverity,
        node_id: Option<NodeId>,
        server_id: Option<ServerId>,
        message: String,
        raised_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            kind,
            severity,
            node_id,
            server_id,
            message,
            raised_at,
            acknowledged_by: None,
            acknowledged_at: None,
        }
    }

    /// The alert identifier.
    #[must_use]
    pub fn id(&self) -> AlertId {
        self.id
    }

    /// The alert kind.
    #[must_use]
    pub fn kind(&self) -> AlertKind {
        self.kind
    }

    /// The severity.
    #[must_use]
    pub fn severity(&self) -> AlertSeverity {
        self.severity
    }

    /// The node the alert concerns, when any.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        self.node_id
    }

    /// The server the alert concerns, when any.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// The alert message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// When the alert was raised.
    #[must_use]
    pub fn raised_at(&self) -> jiff::Timestamp {
        self.raised_at
    }

    /// Whether the alert was acknowledged.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.acknowledged_by.is_none()
    }

    /// The administrator who acknowledged it.
    #[must_use]
    pub fn acknowledged_by(&self) -> Option<UserId> {
        self.acknowledged_by
    }

    /// When it was acknowledged.
    #[must_use]
    pub fn acknowledged_at(&self) -> Option<jiff::Timestamp> {
        self.acknowledged_at
    }

    /// Acknowledge the alert, moving it off the active list.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when already acknowledged.
    pub fn acknowledge(&mut self, actor: UserId, at: jiff::Timestamp) -> Result<(), DomainError> {
        if self.acknowledged_by.is_some() {
            return Err(DomainError::conflict("the alert is already acknowledged"));
        }
        self.acknowledged_by = Some(actor);
        self.acknowledged_at = Some(at);
        Ok(())
    }
}

/// A server's CPU auto-suspension policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuAutoSuspendPolicy {
    enabled: bool,
    threshold_percent: u8,
    window_minutes: u32,
}

impl CpuAutoSuspendPolicy {
    /// Build a policy.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the threshold is not 1..=100 or
    /// the window is zero.
    pub fn new(
        enabled: bool,
        threshold_percent: u8,
        window_minutes: u32,
    ) -> Result<Self, DomainError> {
        if threshold_percent == 0 || threshold_percent > 100 {
            return Err(DomainError::validation(
                "threshold_percent",
                "must be between 1 and 100",
            ));
        }
        if window_minutes == 0 {
            return Err(DomainError::validation(
                "window_minutes",
                "must be positive",
            ));
        }

        Ok(Self {
            enabled,
            threshold_percent,
            window_minutes,
        })
    }

    /// Whether auto-suspension is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The CPU threshold percentage.
    #[must_use]
    pub fn threshold_percent(&self) -> u8 {
        self.threshold_percent
    }

    /// The sustained window in minutes.
    #[must_use]
    pub fn window_minutes(&self) -> u32 {
        self.window_minutes
    }

    /// Decide what a sustained-CPU observation means.
    ///
    /// Crossing the threshold before the window elapses produces a warning; a
    /// sustained crossing suspends only when enabled, and otherwise raises an
    /// alert.
    #[must_use]
    pub fn evaluate(&self, sustained_minutes: u32, above_threshold: bool) -> AutoSuspendOutcome {
        if !above_threshold {
            return AutoSuspendOutcome::Nothing;
        }
        if sustained_minutes < self.window_minutes {
            return AutoSuspendOutcome::Warn;
        }
        if self.enabled {
            AutoSuspendOutcome::Suspend
        } else {
            AutoSuspendOutcome::AlertOnly
        }
    }
}

/// What the monitoring loop does for a server's CPU sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoSuspendOutcome {
    /// Usage is below the threshold.
    Nothing,
    /// Warn the owner; the window has not elapsed.
    Warn,
    /// Suspend the server, notify, and record.
    Suspend,
    /// Auto-suspension is disabled; raise an alert only.
    AlertOnly,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> jiff::Timestamp {
        jiff::Timestamp::from_second(second).expect("valid instant")
    }

    #[test]
    fn audit_entry_records_actor_action_and_outcome() {
        let actor = UserId::new();
        let entry = AuditLogEntry::new(
            AuditLogId::new(),
            AuditLogKind::Admin,
            Some(actor),
            "settings.update".to_owned(),
            Some("panel".to_owned()),
            serde_json::json!({"site_name": "Leaf"}),
            true,
            at(1),
        )
        .expect("valid entry");

        assert_eq!(entry.actor(), Some(actor));
        assert_eq!(entry.action(), "settings.update");
        assert!(entry.is_success());
        assert_eq!(entry.result(), "ok");
    }

    #[test]
    fn failed_login_records_the_attempt() {
        let entry = AuditLogEntry::new(
            AuditLogId::new(),
            AuditLogKind::Login,
            None,
            "login".to_owned(),
            Some("alice@example.test".to_owned()),
            serde_json::json!({}),
            false,
            at(1),
        )
        .expect("valid entry");

        assert_eq!(entry.kind(), AuditLogKind::Login);
        assert!(!entry.is_success());
        assert_eq!(entry.result(), "failed");
    }

    #[test]
    fn blank_action_is_rejected() {
        assert!(
            AuditLogEntry::new(
                AuditLogId::new(),
                AuditLogKind::Server,
                None,
                " ".to_owned(),
                None,
                serde_json::json!({}),
                true,
                at(1),
            )
            .is_err()
        );
    }

    #[test]
    fn audit_filter_matches_actor_action_and_range() {
        let actor = UserId::new();
        let entry = AuditLogEntry::new(
            AuditLogId::new(),
            AuditLogKind::Server,
            Some(actor),
            "rebuild".to_owned(),
            Some("srv-1".to_owned()),
            serde_json::json!({}),
            true,
            at(100),
        )
        .expect("valid");

        let matching = AuditLogFilter {
            kind: Some(AuditLogKind::Server),
            actor: Some(actor),
            action: Some("rebuild".to_owned()),
            subject: Some("srv-1".to_owned()),
            from: Some(at(50)),
            to: Some(at(150)),
        };
        assert!(matching.matches(&entry));

        let wrong_action = AuditLogFilter {
            action: Some("clone".to_owned()),
            ..AuditLogFilter::default()
        };
        assert!(!wrong_action.matches(&entry));
        let out_of_range = AuditLogFilter {
            from: Some(at(101)),
            ..AuditLogFilter::default()
        };
        assert!(!out_of_range.matches(&entry));
    }

    #[test]
    fn monitoring_sample_validates_metric_and_value() {
        let sample = MonitoringSample::new(
            MonitoringSampleId::new(),
            Some(NodeId::new()),
            None,
            "cpu".to_owned(),
            42.5,
            at(1),
        )
        .expect("valid sample");
        assert_eq!(sample.metric(), "cpu");
        assert_eq!(sample.value(), 42.5);

        assert!(
            MonitoringSample::new(
                MonitoringSampleId::new(),
                None,
                None,
                " ".to_owned(),
                1.0,
                at(1),
            )
            .is_err()
        );
        assert!(
            MonitoringSample::new(
                MonitoringSampleId::new(),
                None,
                None,
                "cpu".to_owned(),
                f64::NAN,
                at(1),
            )
            .is_err()
        );
    }

    #[test]
    fn alert_acknowledgement_moves_it_off_the_active_list() {
        let mut alert = Alert::raise(
            AlertId::new(),
            AlertKind::DiskUsage,
            AlertSeverity::Warning,
            Some(NodeId::new()),
            None,
            "disk at 90%".to_owned(),
            at(1),
        );
        assert!(alert.is_active());

        let actor = UserId::new();
        alert.acknowledge(actor, at(2)).expect("acknowledge");
        assert!(!alert.is_active());
        assert_eq!(alert.acknowledged_by(), Some(actor));
        assert!(matches!(
            alert.acknowledge(actor, at(3)),
            Err(DomainError::Conflict(_))
        ));
    }

    #[test]
    fn auto_suspend_policy_evaluates_threshold_and_window() {
        let policy = CpuAutoSuspendPolicy::new(true, 90, 10).expect("valid policy");

        assert_eq!(policy.evaluate(20, false), AutoSuspendOutcome::Nothing);
        assert_eq!(policy.evaluate(5, true), AutoSuspendOutcome::Warn);
        assert_eq!(policy.evaluate(10, true), AutoSuspendOutcome::Suspend);

        let disabled = CpuAutoSuspendPolicy::new(false, 90, 10).expect("valid");
        assert_eq!(disabled.evaluate(10, true), AutoSuspendOutcome::AlertOnly);

        assert!(CpuAutoSuspendPolicy::new(true, 0, 10).is_err());
        assert!(CpuAutoSuspendPolicy::new(true, 101, 10).is_err());
        assert!(CpuAutoSuspendPolicy::new(true, 90, 0).is_err());
    }
}
