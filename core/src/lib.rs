//! The voting rules of `specs/Spec.antt` as a program, with a journal that keeps the promise of
//! `specs/Crash.antt`: a vote leaves only once the disk is sure to hold it.
//!
//! Plain Rust, with the standard library alone. Rattle compiles it as it is, and proves that it has no
//! undefined behavior (`BUILD.bazel`).
//!
//! `voter` is also proved to send the votes of the specification, and never to panic: it is made from
//! `voter/src/lib.rt`, where the proof is. The journal is only tested (`tests/`), and may panic.

pub mod guarded;
pub mod journal;
pub mod voter;

pub use guarded::Guarded;
pub use voter::{Block, Event, Vote, Voter};
