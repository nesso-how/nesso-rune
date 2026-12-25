use crate::{Error, ErrorCode, Name};
use alloc::{collections::BTreeSet, format};

/// The record types a caller can read and write. Writing includes reading, because the answer to a
/// change already tells something about what is there. [`Transaction::apply`](crate::Transaction::apply)
/// checks writes; the host checks reads, and commands before running them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Permissions {
    All,
    /// All of them, also those declared later, but nothing to write.
    Read,
    /// Even with all of them, not what [`check_all`](Self::check_all) guards.
    Only {
        read: Types,
        write: Types,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Types {
    /// Also those declared later.
    All,
    These(BTreeSet<Name>),
}

impl Types {
    fn contains(&self, type_name: &str) -> bool {
        match self {
            Self::All => true,
            Self::These(names) => names.contains(type_name),
        }
    }
}

impl<const N: usize> From<[Name; N]> for Types {
    fn from(names: [Name; N]) -> Self {
        Self::These(names.into())
    }
}

impl Permissions {
    pub fn check_read(&self, type_name: &str) -> Result<(), Error> {
        match self {
            Self::Only { read, write }
                if !read.contains(type_name) && !write.contains(type_name) =>
            {
                Err(denied("read", type_name))
            }
            _ => Ok(()),
        }
    }

    /// For what isn't about some record types only, such as undoing.
    pub fn check_all(&self) -> Result<(), Error> {
        match self {
            Self::All => Ok(()),
            Self::Read => Err(read_only()),
            Self::Only { .. } => Err(Error::new(
                ErrorCode::PermissionDenied,
                "This needs permission to edit everything; ask the person to do it".into(),
            )),
        }
    }

    pub(crate) fn check_write(&self, type_name: &str) -> Result<(), Error> {
        match self {
            Self::Read => Err(read_only()),
            Self::Only { write, .. } if !write.contains(type_name) => {
                Err(denied("write", type_name))
            }
            _ => Ok(()),
        }
    }
}

fn read_only() -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        "You can read but not edit; ask the person for permission to edit".into(),
    )
}

fn denied(action: &str, type_name: &str) -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        format!("No permission to {action} {type_name} records; ask for it before trying again"),
    )
}
