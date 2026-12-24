//! Everything MassEmailSender does that is not user interface.

pub mod address;
pub mod db;
pub mod engine;
pub mod error;
pub mod export;
pub mod finder;
pub mod import;
pub mod message;
pub mod model;
pub mod preflight;
pub mod secrets;
pub mod smtp;

pub use db::Db;
pub use engine::Engine;
pub use error::{Error, Result};

/// Both the SMTP client and the HTTP client use this TLS provider.
/// Safe to call more than once.
#[allow(deprecated)] // `ring` needs no C toolchain on any platform; the notice is about post-quantum key exchange
pub fn init_tls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
