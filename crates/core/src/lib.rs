//! What is valid in a Nesso document: records, operations, references, undo, and permissions.
//! `ARCHITECTURE.md` describes the rules.
//!
//! Without `std` the compiler refuses files, network, clock, and randomness: callers pass in times
//! and ids.
#![no_std]

extern crate alloc;

mod document;
mod error;
mod permissions;
mod record;

pub use document::{
    Author, Computer, Document, Mark, Marked, Merged, Note, Operation, Originals, Part, Seen, Step,
    Transaction, Version, Visit, nesso_types,
};
pub use error::{Error, ErrorCode};
pub use permissions::{Permissions, Types};
pub use record::{Field, FieldKind, Fields, Id, Name, Record, RecordType, Value};
