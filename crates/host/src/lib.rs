//! What Nesso does without a window. Today it saves the document to disk, runs commands, and
//! imports from the previous Nesso; the plugin runtime and sync come next. `ARCHITECTURE.md`
//! describes the choices.

mod commands;
mod error;
pub mod import;
mod order;
pub mod storage;

pub use commands::{Caller, Command, Transaction, commands, orphans};
pub use error::{Error, ErrorCode};
pub use order::ordered;
