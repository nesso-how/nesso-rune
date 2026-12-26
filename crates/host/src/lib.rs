//! What Nesso does without a window. Today it saves the document to disk, runs commands and
//! plugins, and imports from the previous Nesso; sync comes next. `ARCHITECTURE.md` describes the
//! choices.

mod agents;
pub mod cli;
mod commands;
mod error;
pub mod import;
mod order;
mod plugins;
mod relation_types;
mod settings;
pub mod storage;

pub use commands::{
    Caller, Command, Dialogs, Returns, Transaction, commands, name_limit, orphans, person, records,
};
pub use error::{Error, ErrorCode};
pub use order::ordered;
pub use plugins::{
    About, Agreed, Around, Asked, Context, ICONS, Plugins, Scene, Section, Select, Sources, Theme,
    View, file, file_name, read_file,
};
pub use relation_types::suggested;
pub use settings::{Choices, choices, choose, plugins as chosen_plugins};
