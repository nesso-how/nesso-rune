use std::{borrow::Cow, fmt, path::Path};

/// A path for a person to read, without Windows' extended-length prefix. Keep the original for I/O.
pub fn display_path(path: &Path) -> Cow<'_, str> {
    let path = path.to_string_lossy();
    if !cfg!(windows) {
        return path;
    }
    let path = if path.contains('/') {
        path.replace('/', "\\").into()
    } else {
        path
    };
    let Some(rest) = path.strip_prefix(r"\\?\") else {
        return path;
    };
    if rest
        .get(..4)
        .is_some_and(|tag| tag.eq_ignore_ascii_case(r"UNC\"))
    {
        format!(r"\\{}", &rest[4..]).into()
    } else {
        rest.to_owned().into()
    }
}

/// Why the host couldn't do something. The message says how to fix it, for people and agents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
    /// What went wrong, in the words of who refused, for who writes the message in another language.
    /// The message has it too, except for the settings.
    pub reason: Option<String>,
}

impl Error {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            reason: None,
        }
    }

    /// `message` writes the message around the reason.
    pub(crate) fn because(
        code: ErrorCode,
        reason: impl fmt::Display,
        message: impl FnOnce(&str) -> String,
    ) -> Self {
        let reason = reason.to_string();
        Self {
            code,
            message: message(&reason),
            reason: Some(reason),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    /// The core refused a change.
    Core(nesso_core::ErrorCode),
    /// Something in the file isn't valid; a backup helps.
    Damaged,
    /// The disk or the system refused, for example for lack of space or permissions.
    Disk,
    /// What a command of a plugin returns doesn't fit in one file.
    FileTooLong,
    /// The shared folder can't be linked yet: none of what is in it can be read.
    FolderNotReady,
    InUse,
    /// A command got an unknown parameter, a wrong one, or not all it needs.
    InvalidParameter,
    /// Something in `settings.json` isn't valid.
    InvalidSettings,
    /// A plugin's manifest or code doesn't let Nesso enable it.
    InvalidPlugin,
    /// The document isn't there, but something of it is, such as its backups.
    Missing,
    /// In characters. As `u32`, because errors are returned by value and must stay small.
    NameTooLong {
        limit: u32,
        length: u32,
    },
    NewerFormat,
    /// The folder chosen for the backups isn't there. The reason is its path.
    NoBackupFolder,
    /// The folder of a plugin isn't there, or leads elsewhere. The reason is its path.
    NoPluginFolder,
    /// The shared folder isn't there. The reason is its path.
    NoSharedFolder,
    /// Only a person can undo or redo the changes of others.
    NotYourChange,
    /// A document from before the last format, or a backup of the previous Nesso from before its own.
    OlderFormat,
    /// A copy can't replace one of Nesso's own files.
    OwnFile,
    /// The code of a plugin threw an error, or was stopped.
    PluginFailed,
    /// The person turned it off in the settings.
    PluginOff,
    /// One in a folder now asks for more than the person agreed to. The reason is its id.
    PluginWantsMore,
    /// The same for a script.
    ScriptFailed,
    UnknownCommand,
    /// A backup to restore can't be read.
    UnusableBackup,
    /// It needs Nesso's window to be open.
    WindowClosed,
}

impl ErrorCode {
    /// The code outside Rust. It never changes, because plugins and agents rely on it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Core(code) => code.as_str(),
            Self::Damaged => "damaged",
            Self::Disk => "disk",
            Self::FileTooLong => "file-too-long",
            Self::FolderNotReady => "folder-not-ready",
            Self::InUse => "in-use",
            Self::InvalidParameter => "invalid-parameter",
            Self::InvalidPlugin => "invalid-plugin",
            Self::InvalidSettings => "invalid-settings",
            Self::Missing => "missing",
            Self::NameTooLong { .. } => "name-too-long",
            Self::NewerFormat => "newer-format",
            Self::NoBackupFolder => "no-backup-folder",
            Self::NoPluginFolder => "no-plugin-folder",
            Self::NoSharedFolder => "no-shared-folder",
            Self::NotYourChange => "not-your-change",
            Self::OlderFormat => "older-format",
            Self::OwnFile => "own-file",
            Self::PluginFailed => "plugin-failed",
            Self::PluginOff => "plugin-off",
            Self::PluginWantsMore => "plugin-wants-more",
            Self::ScriptFailed => "script-failed",
            Self::UnknownCommand => "unknown-command",
            Self::UnusableBackup => "unusable-backup",
            Self::WindowClosed => "window-closed",
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode as Sqlite;
        match error.sqlite_error_code() {
            Some(Sqlite::DatabaseBusy | Sqlite::DatabaseLocked) => in_use(),
            // `Unknown` is a missing table or column; `None` is a value of the wrong type.
            None | Some(Sqlite::DatabaseCorrupt | Sqlite::NotADatabase | Sqlite::Unknown) => {
                damaged(error)
            }
            Some(_) => disk(error),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        disk(error)
    }
}

impl From<nesso_core::Error> for Error {
    fn from(error: nesso_core::Error) -> Self {
        Self::new(ErrorCode::Core(error.code), error.message)
    }
}

pub(crate) fn in_use() -> Error {
    Error::new(
        ErrorCode::InUse,
        "The document is already open; close it there, or use that Nesso",
    )
}

pub(crate) fn damaged(reason: impl fmt::Display) -> Error {
    Error::because(ErrorCode::Damaged, reason, |reason| {
        format!("The document can't be read ({reason}); restore a backup, or start from empty")
    })
}

pub(crate) fn disk(reason: impl fmt::Display) -> Error {
    Error::because(ErrorCode::Disk, reason, |reason| {
        format!(
            "The disk can't be read or written ({reason}); check its free space and permissions, \
             then try again"
        )
    })
}
