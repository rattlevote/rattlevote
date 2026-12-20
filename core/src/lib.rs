//! The voting rules of `specs/Spec.antt` as a program, with a journal that keeps the promise of
//! `specs/Crash.antt`: a vote leaves only once the disk is sure to hold it.
//!
//! Plain Rust, with the standard library alone. Rattle compiles it as it is, and proves that it has no
//! undefined behavior (`BUILD.bazel`).
//!
//! `voter` and `keeper` are also proved, and never panic: they are made from `voter/src/lib.rt` and
//! `keeper/src/lib.rt`, where the proofs are. `voter` sends the votes of the specification. `keeper`
//! lets none out before the disk said that it holds it, and reads the file back after a stop at any
//! byte. `disk`, the file itself, and `guarded`, which joins the two, are only tested (`tests/`).

pub mod disk;
pub mod guarded;
pub mod keeper;
pub mod voter;

pub use guarded::{Guarded, Lost};
pub use voter::{Block, Event, Vote, Voter};
