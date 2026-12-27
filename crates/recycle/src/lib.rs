//! The Windows Recycle Bin: [`recycle`] moves one file there and says where it went, [`put_back`]
//! brings it back. Elsewhere the crate is empty.
//!
//! **Never erased.** `IFileOperation`, the usual way to recycle, erases a file its bin can't take: one
//! larger than the bin may hold is deleted for good and reported as done, with no way to know
//! beforehand (its `PreDeleteItem` says the file will be recycled; `FOF_WANTNUKEWARNING` puts a
//! question on the screen). So this crate asks the layer below it, [`ITransferSource`]: its
//! `RecycleItem` recycles or fails, and says why ([`Refused`]). Measured on Windows Server 2025
//! (10.0.26100), 2026-12-27, on NTFS, exFAT and a network share.
//!
//! **Back as it was.** A file in the bin has the bin's access rights, and a plain rename would bring
//! them back with it: other people who use the computer could no longer open the photo.
//! `ITransferSource::MoveItem` gives it its folder's rights again, and fails when something is at its
//! place, so nothing is ever replaced.
//!
//! One of LightCraft's crates allowed `unsafe` (listed in AGENTS.md and exempt in `cargo xtask
//! roots`): the calls live in the `shell` module, each block with a `// SAFETY:` note.
//!
//! [`ITransferSource`]: https://learn.microsoft.com/windows/win32/api/shobjidl_core/nn-shobjidl_core-itransfersource
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[cfg(windows)]
mod shell;
#[cfg(windows)]
pub use shell::{put_back, recycle};

/// Why a file did not go to the Recycle Bin. It is still where it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// There is no bin for its drive: a network share, or the bin is turned off (in its
    /// properties, or by policy).
    NoBin,
    /// The file is larger than the bin of its drive may hold. Smaller files there do go.
    TooLarge,
    /// Anything else, in words.
    Failed(String),
}
