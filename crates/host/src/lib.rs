//! What Nesso does without a window. Today it saves the document to disk; commands, the plugin
//! runtime, and sync come next. `ARCHITECTURE.md` describes the choices.

mod error;
pub mod storage;

pub use error::{Error, ErrorCode};
