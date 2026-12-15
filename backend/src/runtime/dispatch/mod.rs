//! Channel-based subscription and throttling for native clients.
pub mod manager;
mod message;

pub use manager::{EventBus, PendingEvent, MAX_PENDING_EVENTS_PER_CONNECTION};
pub use message::{EngineMessage, SubscriptionCommand};
