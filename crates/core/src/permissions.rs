use crate::{Error, ErrorCode, Name};
use alloc::{collections::BTreeSet, format};

/// The record types a caller can read and write. Writing includes reading, because the answer to a
/// change already tells something about what is there. [`Transaction::apply`](crate::Transaction::apply)
/// checks writes; the host checks reads, and commands before running them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Permissions {
    All,
    Only {
        read: BTreeSet<Name>,
        write: BTreeSet<Name>,
    },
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

    pub(crate) fn check_write(&self, type_name: &str) -> Result<(), Error> {
        match self {
            Self::Only { write, .. } if !write.contains(type_name) => {
                Err(denied("write", type_name))
            }
            _ => Ok(()),
        }
    }
}

fn denied(action: &str, type_name: &str) -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        format!("No permission to {action} {type_name} records; ask for it before trying again"),
    )
}
