mod chain;
mod confine;
mod host;
mod kind;
mod publish;
mod set;
mod stage;
mod unpack;
mod worker;

pub use host::{Done, Progress, Request, Unpacker, clean_up};
pub use kind::looks_like_archive;
pub use publish::rename_new;
pub use set::{PartSet, SetKey};
pub use worker::serve_if_asked;

use std::io;

use zdd_core::{ArchiveProblem, ArchiveTrouble};

pub(crate) type Outcome<T> = Result<T, ArchiveProblem>;

pub(crate) fn trouble(kind: ArchiveTrouble, detail: impl std::fmt::Display) -> ArchiveProblem {
    ArchiveProblem::new(kind, detail.to_string())
}

pub(crate) fn disk(error: &io::Error) -> ArchiveProblem {
    let kind = match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded | io::ErrorKind::FileTooLarge => {
            ArchiveTrouble::NoRoom
        }
        _ => ArchiveTrouble::Disk,
    };
    trouble(kind, error)
}
