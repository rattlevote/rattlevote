//! The voting rules of `specs/Spec.antt` as a program, with a journal that keeps the promise of
//! `specs/Crash.antt`: a vote leaves only once the disk is sure to hold it.
//!
//! Plain Rust, with the standard library alone. Rattle compiles it as it is, and proves that it has no
//! undefined behavior (`BUILD.bazel`).
//!
//! `voter`, `keeper` and `link` are also proved, and never panic: they are made from
//! `voter/src/lib.rt`, `keeper/src/lib.rt` and `link/src/lib.rt`, where the proofs are. `voter` sends the votes of the specification. `keeper`
//! lets none out before the disk said that it holds it, and reads the file back after a stop at any
//! byte. `link` gives votes to sign only to a program that decides, and says when two answers are the
//! same. `disk`, the file itself, and `guarded`, which joins them, are only tested (`tests/`).

pub mod disk;
pub mod guarded;
pub mod keeper;
pub mod link;
pub mod voter;

pub use guarded::{Guarded, Linked, Lost};
pub use link::{Answer, Start, same_votes, start};
pub use voter::{Block, Event, Vote, Voter};
