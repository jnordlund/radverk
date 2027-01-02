//! What a tab last did. Code compares variants and only the UI reads labels.
//! A status can be replaced at any time, so never derive session state from it.
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    // Demo results
    Simulated,
    Unsupported,
    Streaming,
    CancelledPartial,
    // A submitted run
    Running,
    WaitingForCredentials,
    Cancelling,
    Done,
    Partial,
    EstimatedPlan,
    Profiled,
    TransactionStarted,
    Committed,
    RolledBack,
    Failed,
    Cancelled,
    TimedOut,
    Disconnected,
    // The target changed under the tab
    ProfileChanged,
    DatabaseChanged,
    // Table previews
    Reading,
    TablePreview,
    ReadFailed(&'static str),
    Updating,
    Inserting,
    Deleting,
    Importing,
    ReloadRequired,
}

impl Status {
    /// Local history stores and filters these labels. Changing one affects
    /// entries that are already saved.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Simulated => "Simulated",
            Self::Unsupported => "Unsupported SQL",
            Self::Streaming => "Streaming",
            Self::CancelledPartial => "Cancelled · Partial",
            Self::Running => "Running",
            Self::WaitingForCredentials => crate::query::WAITING_FOR_KEYCHAIN,
            Self::Cancelling => "Cancelling",
            Self::Done => "Done",
            Self::Partial => "Partial",
            Self::EstimatedPlan => "Estimated plan",
            Self::Profiled => "Profiled",
            Self::TransactionStarted => "Transaction started",
            Self::Committed => "Committed",
            Self::RolledBack => "Rolled back",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
            Self::TimedOut => "Timed out",
            Self::Disconnected => "Disconnected",
            Self::ProfileChanged => "Profile changed",
            Self::DatabaseChanged => "Database changed",
            Self::Reading => "Reading…",
            Self::TablePreview => "Table preview",
            Self::ReadFailed(reason) => reason,
            Self::Updating => "Updating…",
            Self::Inserting => "Inserting…",
            Self::Deleting => "Deleting…",
            Self::Importing => "Importing CSV…",
            Self::ReloadRequired => "Reload required",
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.label())
    }
}
