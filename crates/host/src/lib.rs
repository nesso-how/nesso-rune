//! What Nesso does without a window. Today it saves the document to disk and runs commands; the
//! plugin runtime and sync come next. `ARCHITECTURE.md` describes the choices.

mod commands;
mod error;
pub mod storage;

pub use commands::{Caller, Command, commands, orphans};
pub use error::{Error, ErrorCode};
