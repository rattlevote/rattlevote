//! The voting rules of `specs/Spec.antt` as a program, with a journal that keeps the promise of
//! `specs/Crash.antt`: a vote leaves only once the disk is sure to hold it.
//!
//! Plain Rust, with the standard library alone. Rattle compiles it as it is, and proves that it has no
//! undefined behavior (`BUILD.bazel`).
//!
//! That is all that is proved of this program. The theorems are about the specification, and that
//! the program follows it is tested (`tests/`), and not proved yet. It may also panic.

pub mod guarded;
pub mod journal;
pub mod voter;

pub use guarded::Guarded;
pub use voter::{Block, Event, Vote, Voter};
