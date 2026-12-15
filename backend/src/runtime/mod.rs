//! In-process state and task notifications. No HTTP listener or socket transport.
pub mod dispatch;
pub mod events;
pub mod helpers;
pub mod state;

pub use dispatch::EventBus;
pub use helpers::{broadcast_account_list_changed, set_active_uid};
pub use state::AppState;
