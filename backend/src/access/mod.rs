//! Password, recovery and TOTP utilities for local access.
pub mod error;
pub mod password;
pub mod rate_limiter;
pub mod recovery;
pub mod store;
pub mod totp;
pub mod types;

pub use error::AccessError;
pub use password::{PasswordManager, MIN_PASSWORD_LENGTH};
pub use rate_limiter::RateLimiter;
pub use recovery::{RecoveryCodeManager, RECOVERY_CODE_COUNT};
pub use store::{AuthStore, DEFAULT_AUTH_STORE_PATH};
pub use totp::{TOTPManager, DEFAULT_ISSUER, TOTP_DIGITS, TOTP_SKEW, TOTP_STEP};
pub use types::{AccessConfig, AuthCredentials, AuthMode, LoginAttempt, RecoveryCode};
