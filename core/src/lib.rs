//! The voting rules of `specs/Spec.antt` as a program, with a journal that keeps the promise of
//! `specs/Crash.antt`: a vote leaves only once the disk is sure to hold it.
//!
//! NOT PROVED. The theorems are about the specification. That this program follows it is tested
//! (`tests/`), and not proved yet.
//!
//! Plain Rust, with the standard library alone, so that Rattle can compile it as it is.

pub mod guarded;
pub mod journal;
pub mod voter;

pub use guarded::Guarded;
pub use voter::{Block, Event, Vote, Voter};
