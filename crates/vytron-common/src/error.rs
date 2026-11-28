//! A single, explicit error type.
//!
//! VYTRON never panics on user input or on missing platform data: every fallible
//! operation returns [`Result`], and the UI renders [`VytronError::user_message`]
//! instead of a raw `Debug` dump.

use std::fmt;

/// Convenient result alias used across the workspace.
pub type Result<T> = std::result::Result<T, VytronError>;

/// Everything that can go wrong while VYTRON talks to the operating system,
/// the local database, or its own parsers.
#[derive(Debug)]
pub enum VytronError {
    /// An I/O failure, with the path/operation that failed.
    Io {
        context: String,
        source: std::io::Error,
    },
    /// A platform data source existed but could not be parsed.
    Parse(String),
    /// SQLite failure.
    Database(String),
    /// The platform genuinely cannot provide this data.
    Unsupported(String),
    /// The operation needs privileges VYTRON does not have.
    Permission(String),
    /// Caller supplied something invalid.
    InvalidInput(String),
    /// Safety guard refused the operation on purpose.
    Refused(String),
    /// Bug or impossible state.
    Internal(String),
}

impl VytronError {
    /// Attach a human readable context to an I/O error.
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }

    /// Short, user facing description. Never contains stack traces.
    pub fn user_message(&self) -> String {
        match self {
            Self::Io { context, source } => format!("{context}: {source}"),
            Self::Parse(m) => format!("Could not read system information: {m}"),
            Self::Database(m) => format!("Local database error: {m}"),
            Self::Unsupported(m) => m.clone(),
            Self::Permission(m) => m.clone(),
            Self::InvalidInput(m) => m.clone(),
            Self::Refused(m) => m.clone(),
            Self::Internal(m) => format!("Internal error: {m}"),
        }
    }

    /// True when the operation could plausibly succeed with elevation.
    pub fn needs_elevation(&self) -> bool {
        matches!(self, Self::Permission(_))
    }
}

impl fmt::Display for VytronError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for VytronError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<std::io::Error> for VytronError {
    fn from(source: std::io::Error) -> Self {
        Self::Io {
            context: "system call failed".to_string(),
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_error_keeps_context() {
        let err = VytronError::io(
            "reading /proc/meminfo",
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing"),
        );
        assert!(err.user_message().contains("reading /proc/meminfo"));
        assert!(err.user_message().contains("missing"));
        assert!(!err.needs_elevation());
    }

    #[test]
    fn permission_error_requests_elevation() {
        let err = VytronError::Permission("SMART data needs root".into());
        assert!(err.needs_elevation());
    }

    #[test]
    fn display_matches_user_message() {
        let err = VytronError::Unsupported("No GPU detected".into());
        assert_eq!(err.to_string(), "No GPU detected");
    }
}
