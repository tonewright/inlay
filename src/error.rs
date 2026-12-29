// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{self, Write};

/// Failure while reading, editing, constructing or writing a model.
///
/// Format with `{error}` for a single line of text. Control characters in field names
/// and messages are escaped. Match variants for control flow and use the original
/// [JSON pointer](Self::Invalid) to locate a field. Message wording may change.
#[non_exhaustive]
#[derive(Debug)]
pub enum ReadError {
    /// Malformed container, inconsistent data or invalid operation arguments.
    Malformed(String),
    /// An unsupported feature or layout, such as an external buffer.
    Unsupported(String),
    /// A structural or semantic error located by a JSON pointer.
    Invalid {
        /// JSON pointer relative to the document or the object being checked.
        /// Some checks identify a containing table or a field shared by several entries.
        path: String,
        /// Failed requirement.
        reason: String,
    },
    /// A decoded output or metadata block exceeded its caller's budget in bytes.
    Limit {
        /// Requested number of bytes, saturated on overflow.
        requested: usize,
        /// Maximum permitted number of bytes.
        limit: usize,
    },
    /// The logical validation workload exceeded the configured ceiling.
    ValidationLimit {
        /// Maximum number of elements and referenced rows.
        limit: usize,
    },
    /// A supplied reader or writer failed. Inspect the original error with its kind and source.
    Io(std::io::Error),
}

impl ReadError {
    #[cold]
    pub(crate) fn in_accessor(self, id: usize) -> Self {
        match self {
            Self::Malformed(reason) => Self::Malformed(format!("/accessors/{id}: {reason}")),
            other => other,
        }
    }

    #[cold]
    pub(crate) fn at(self, path: impl Into<String>) -> Self {
        match self {
            Self::Malformed(reason) => invalid(path, reason),
            other => other,
        }
    }
}

struct Line<'a, 'b>(&'a mut fmt::Formatter<'b>);

impl Write for Line<'_, '_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let mut start = 0;
        for (i, ch) in text.char_indices() {
            if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
                self.0.write_str(&text[start..i])?;
                write!(self.0, "{}", ch.escape_debug())?;
                start = i + ch.len_utf8();
            }
        }
        self.0.write_str(&text[start..])
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut line = Line(f);
        match self {
            Self::Invalid { path, reason } => {
                if !path.is_empty() { write!(line, "{path}: ")?; }
                line.write_str(reason)
            }
            Self::Malformed(reason) => write!(line, "invalid data: {reason}"),
            Self::Unsupported(reason) => write!(line, "unsupported: {reason}"),
            Self::Limit { requested, limit } => write!(line, "byte limit exceeded: requested {requested}, limit {limit}"),
            Self::ValidationLimit { limit } => write!(line, "validation limit exceeded: element budget {limit}"),
            Self::Io(error) => write!(line, "I/O error: {error}"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Io(e) = self { Some(e) } else { None }
    }
}

impl From<std::io::Error> for ReadError {
    fn from(e: std::io::Error) -> Self { Self::Io(e) }
}

pub(crate) type Result<T> = std::result::Result<T, ReadError>;

pub(crate) fn invalid(path: impl Into<String>, reason: impl Into<String>) -> ReadError {
    ReadError::Invalid { path: path.into(), reason: reason.into() }
}

#[cold]
pub(crate) fn json_error(error: impl fmt::Display) -> ReadError {
    ReadError::Malformed(format!("JSON: {error}"))
}
