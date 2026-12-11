//! Shared inbox: authorized issue events delivered from the committed outbox to
//! each eligible recipient, and the recipient's paginated, re-authorized view.
mod delivery;
mod query;
pub use delivery::{
    CONSUMER, RECIPIENT_BATCH, TOPICS, activate, consumers, deliver_event, eligible, run,
};
pub use query::query;
