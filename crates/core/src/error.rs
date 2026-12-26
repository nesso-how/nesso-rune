use alloc::string::String;
use core::fmt;

/// Why the core refused something. The message says how to fix it, for people and agents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
}

impl Error {
    pub(crate) fn new(code: ErrorCode, message: String) -> Self {
        Self { code, message }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl core::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    AlreadyExists,
    IdenticalRelations,
    InvalidId,
    InvalidRecordType,
    InvalidValue,
    KeyField,
    MissingField,
    MissingReference,
    NotFound,
    OutdatedStep,
    PermissionDenied,
    RecordTypeInUse,
    SelfRelation,
    UnknownField,
    UnknownRecordType,
    WrongVersion,
}

impl ErrorCode {
    /// The code outside Rust. It never changes, because plugins and agents rely on it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AlreadyExists => "already-exists",
            Self::IdenticalRelations => "identical-relations",
            Self::InvalidId => "invalid-id",
            Self::InvalidRecordType => "invalid-record-type",
            Self::InvalidValue => "invalid-value",
            Self::KeyField => "key-field",
            Self::MissingField => "missing-field",
            Self::MissingReference => "missing-reference",
            Self::NotFound => "not-found",
            Self::OutdatedStep => "outdated-step",
            Self::PermissionDenied => "permission-denied",
            Self::RecordTypeInUse => "record-type-in-use",
            Self::SelfRelation => "self-relation",
            Self::UnknownField => "unknown-field",
            Self::UnknownRecordType => "unknown-record-type",
            Self::WrongVersion => "wrong-version",
        }
    }
}
