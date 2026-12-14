//! Adapter-owned Meros payload types, type keys and relation schemas for
//! projection v1.
//!
//! Payloads carry only validated contract attributes. Business UUIDs live in
//! the consumer's external identity directory and Meros `ObjectId`s never
//! appear in payloads or in any external response.

use meros_core::{MerosError, Multiplicity, RoleTarget, Store, TypeKey};

/// Contract kind / adapter-owned stable Meros type key for a project.
pub const KIND_PROJECT: &str = "mcbtodo.project/v1";
/// Contract kind / adapter-owned stable Meros type key for a task.
pub const KIND_TASK: &str = "mcbtodo.task/v1";
/// Contract kind / adapter-owned stable Meros type key for a work unit.
pub const KIND_WORK_UNIT: &str = "mcbtodo.work-unit/v1";
/// Contract kind / adapter-owned stable Meros type key for a calendar event.
pub const KIND_CALENDAR_EVENT: &str = "mcbtodo.calendar-event/v1";
/// Contract kind / adapter-owned stable Meros type key for a reminder.
pub const KIND_REMINDER: &str = "mcbtodo.reminder/v1";
/// Contract kind / adapter-owned stable Meros type key for an inbox entry.
pub const KIND_INBOX_ENTRY: &str = "mcbtodo.inbox-entry/v1";

/// Relation schema for `refs[].rel == "project"`.
pub const SCHEMA_REF_PROJECT: &str = "mcbtodo.projection.ref.project";
/// Relation schema for `refs[].rel == "parent_task"`.
pub const SCHEMA_REF_PARENT_TASK: &str = "mcbtodo.projection.ref.parent_task";
/// Relation schema for `refs[].rel == "depends_on"`.
pub const SCHEMA_REF_DEPENDS_ON: &str = "mcbtodo.projection.ref.depends_on";
/// Relation schema for `refs[].rel == "template"`.
pub const SCHEMA_REF_TEMPLATE: &str = "mcbtodo.projection.ref.template";
/// Relation schema for `refs[].rel == "target"`.
pub const SCHEMA_REF_TARGET: &str = "mcbtodo.projection.ref.target";

/// Registry contains every adapter-owned type key.
pub const TYPE_KEYS: [&str; 6] = [
    KIND_PROJECT,
    KIND_TASK,
    KIND_WORK_UNIT,
    KIND_CALENDAR_EVENT,
    KIND_REMINDER,
    KIND_INBOX_ENTRY,
];

/// All relation schemas owned by the adapter.
pub const SCHEMA_KEYS: [&str; 5] = [
    SCHEMA_REF_PROJECT,
    SCHEMA_REF_PARENT_TASK,
    SCHEMA_REF_DEPENDS_ON,
    SCHEMA_REF_TEMPLATE,
    SCHEMA_REF_TARGET,
];

/// One of the six contract entity kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityKind {
    Project,
    Task,
    WorkUnit,
    CalendarEvent,
    Reminder,
    InboxEntry,
}

impl EntityKind {
    /// Parse a contract `kind` string; unknown values are `None`.
    pub fn from_contract(kind: &str) -> Option<Self> {
        match kind {
            KIND_PROJECT => Some(Self::Project),
            KIND_TASK => Some(Self::Task),
            KIND_WORK_UNIT => Some(Self::WorkUnit),
            KIND_CALENDAR_EVENT => Some(Self::CalendarEvent),
            KIND_REMINDER => Some(Self::Reminder),
            KIND_INBOX_ENTRY => Some(Self::InboxEntry),
            _ => None,
        }
    }

    /// Contract `kind` string, which is also the registered Meros type key.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => KIND_PROJECT,
            Self::Task => KIND_TASK,
            Self::WorkUnit => KIND_WORK_UNIT,
            Self::CalendarEvent => KIND_CALENDAR_EVENT,
            Self::Reminder => KIND_REMINDER,
            Self::InboxEntry => KIND_INBOX_ENTRY,
        }
    }
}

/// Closed set of projection v1 reference relations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefRel {
    Project,
    ParentTask,
    DependsOn,
    Template,
    Target,
}

impl RefRel {
    /// Parse a contract `rel` string; unknown values are `None`.
    pub fn from_contract(rel: &str) -> Option<Self> {
        match rel {
            "project" => Some(Self::Project),
            "parent_task" => Some(Self::ParentTask),
            "depends_on" => Some(Self::DependsOn),
            "template" => Some(Self::Template),
            "target" => Some(Self::Target),
            _ => None,
        }
    }

    /// Contract `rel` string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::ParentTask => "parent_task",
            Self::DependsOn => "depends_on",
            Self::Template => "template",
            Self::Target => "target",
        }
    }

    /// Adapter-owned Meros relation schema key for this reference relation.
    pub fn schema_key(self) -> &'static str {
        match self {
            Self::Project => SCHEMA_REF_PROJECT,
            Self::ParentTask => SCHEMA_REF_PARENT_TASK,
            Self::DependsOn => SCHEMA_REF_DEPENDS_ON,
            Self::Template => SCHEMA_REF_TEMPLATE,
            Self::Target => SCHEMA_REF_TARGET,
        }
    }
}

/// Date-only span (`active_period`, `when`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateSpan {
    pub start: String,
    pub through: String,
}

/// Timestamp span (`active_period`, `when`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimeSpan {
    pub start: String,
    pub end: String,
    pub timezone: String,
}

/// Date or date-time span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    Date(DateSpan),
    DateTime(DateTimeSpan),
}

/// Date-only deadline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateDeadline {
    pub value: String,
}

/// Date-time deadline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimeDeadline {
    pub value: String,
    pub timezone: String,
}

/// Date or date-time deadline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deadline {
    Date(DateDeadline),
    DateTime(DateTimeDeadline),
}

/// Availability enum shared by calendar events and work-unit time blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Busy,
    Free,
}

impl Availability {
    /// Contract string form.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Free => "free",
        }
    }
}

/// One validated work-unit time block; order is preserved from the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeBlock {
    pub start: String,
    pub end: String,
    pub timezone: String,
    pub availability: Availability,
}

/// Recurrence frequency for reminder schedules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Daily,
    Weekly,
}

/// DST policy for recurring reminders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DstPolicy {
    pub gap: String,
    pub fold: String,
}

/// Persisted recurrence rule (never expanded by this consumer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceRule {
    pub start: String,
    pub through: Option<String>,
    pub time: String,
    pub timezone: String,
    pub frequency: Frequency,
    pub interval: u64,
    pub dst: DstPolicy,
}

/// Persisted reminder schedule (once or recurring).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReminderSchedule {
    Once { value: String, timezone: String },
    Recurring(RecurrenceRule),
}

/// Project payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPayload {
    pub status: String,
    pub active_period: Option<Span>,
    pub deadline: Option<Deadline>,
    pub tags: Vec<String>,
}

/// Task payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskPayload {
    pub status: String,
    pub priority: String,
    pub active_period: Option<Span>,
    pub deadline: Option<Deadline>,
    pub tags: Vec<String>,
}

/// Work-unit payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkUnitPayload {
    pub status: String,
    pub priority: String,
    pub estimated_minutes: Option<u64>,
    pub deadline: Option<Deadline>,
    pub time_blocks: Vec<TimeBlock>,
    pub workflow_revision: Option<String>,
    pub tags: Vec<String>,
}

/// Calendar-event payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventPayload {
    pub when: Span,
    pub availability: Availability,
    pub tags: Vec<String>,
}

/// Reminder payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderPayload {
    pub schedule: ReminderSchedule,
}

/// Inbox-entry payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxEntryPayload {
    pub captured_at: String,
    pub tags: Vec<String>,
}

/// Register the adapter's stable type keys and relation schemas on a fresh
/// store. These registrations are adapter choices; meros-core knows none of
/// these domain names.
pub fn register_adapter(store: &mut Store) -> Result<(), MerosError> {
    store.register_type::<ProjectPayload>(KIND_PROJECT)?;
    store.register_type::<TaskPayload>(KIND_TASK)?;
    store.register_type::<WorkUnitPayload>(KIND_WORK_UNIT)?;
    store.register_type::<CalendarEventPayload>(KIND_CALENDAR_EVENT)?;
    store.register_type::<ReminderPayload>(KIND_REMINDER)?;
    store.register_type::<InboxEntryPayload>(KIND_INBOX_ENTRY)?;

    store.register_schema(
        SCHEMA_REF_PROJECT,
        [
            ("source", RoleTarget::Any, Multiplicity::ExactlyOne),
            (
                "target",
                RoleTarget::Data(TypeKey::from(KIND_PROJECT)),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        SCHEMA_REF_PARENT_TASK,
        [
            (
                "source",
                RoleTarget::Data(TypeKey::from(KIND_WORK_UNIT)),
                Multiplicity::ExactlyOne,
            ),
            (
                "target",
                RoleTarget::Data(TypeKey::from(KIND_TASK)),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        SCHEMA_REF_DEPENDS_ON,
        [
            (
                "source",
                RoleTarget::Data(TypeKey::from(KIND_WORK_UNIT)),
                Multiplicity::ExactlyOne,
            ),
            (
                "target",
                RoleTarget::Data(TypeKey::from(KIND_WORK_UNIT)),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        SCHEMA_REF_TEMPLATE,
        [
            (
                "source",
                RoleTarget::Data(TypeKey::from(KIND_TASK)),
                Multiplicity::ExactlyOne,
            ),
            (
                "target",
                RoleTarget::Data(TypeKey::from(KIND_TASK)),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        SCHEMA_REF_TARGET,
        [
            (
                "source",
                RoleTarget::Data(TypeKey::from(KIND_REMINDER)),
                Multiplicity::ExactlyOne,
            ),
            ("target", RoleTarget::Any, Multiplicity::ExactlyOne),
        ],
    )?;
    Ok(())
}
