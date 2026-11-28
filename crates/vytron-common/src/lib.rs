//! VYTRON — shared foundational types, errors and utilities.
//!
//! Every other crate in the workspace depends on this crate, so it deliberately
//! has almost no dependencies (only `serde`, for report/profile serialisation).
//!
//! The module split is intentional:
//!
//! * [`error`] — one error type for the whole application.
//! * [`fmt`] — human readable formatting of sizes, frequencies and percentages.
//! * [`model`] — the domain types that cross crate boundaries (CPU, RAM, disks…).
//! * [`logging`] — dependency-free structured file logging.
//! * [`time`] — UTC timestamp formatting without pulling in `chrono`.

#![forbid(unsafe_code)]

pub mod error;
pub mod fmt;
pub mod logging;
pub mod model;
pub mod time;
pub mod vdf;

pub use error::{Result, VytronError};
pub use model::*;

/// Product identity, used by the UI, reports and the installer.
pub const APP_NAME: &str = "VYTRON";
pub const APP_ORG: &str = "VYTRON LABS";
pub const APP_TAGLINE: &str = "Revive your hardware. Redefine your performance.";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_REPO: &str = "https://github.com/vytron-labs/vytron";
pub const APP_LICENSE: &str = "Apache-2.0";

/// Format version of the diagnostic report produced by VYTRON.
pub const REPORT_FORMAT_VERSION: u32 = 1;
