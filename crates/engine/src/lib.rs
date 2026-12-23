//! The `Vault` and everything computed from it: index, link resolution, search, rename.
//!
//! Only `Vault` changes the index. `search` and `refactor` read it and return plain data.

mod index;
mod refactor;
mod resolve;
mod scope;
mod search;
mod text;
mod types;
mod vault;
mod walk;

pub use types::*;
pub use vault::{EventHandler, Vault};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] mdvault_storage::Error),
    #[error("the vault is still being indexed")]
    NotReady,
    #[error("the rename plan is out of date")]
    StalePlan,
    #[error("there is no rename to undo")]
    NothingToUndo,
    #[error("{0} is not a text file in UTF-8")]
    NotText(String),
    #[error("the record of the last rename can't be used: {0}")]
    Journal(String),
    #[error("the list of what was removed from the vault could not be saved: {0}")]
    Choices(std::io::Error),
    #[error("{0} was removed from the vault")]
    Removed(mdvault_storage::RelPath),
    #[error(
        "The last rename was interrupted. Undo it with File > Undo Last Rename, or reopen mdvault to finish it."
    )]
    UnfinishedRename,
}
