//! The voter and its journal, on a real file: `keeper::Keeper` and `link::Link`, which are proved, on
//! `disk::FileDisk`, which is tested.

use std::fs;
use std::io;
use std::path::Path;

use crate::disk::FileDisk;
use crate::keeper::{self, Disk, Keeper};
use crate::link::{Answer, Link};
use crate::voter::{Block, Event, Fact, Id, Slot, Vote};

/// Why there is no history to vote from. The caller has to stay silent.
#[derive(Debug)]
pub enum Lost {
    Io(io::Error),
    /// The file is not a journal, or a record that votes may rest on is damaged.
    Unreadable,
    /// It is the journal of another validator.
    WrongOwner,
}

pub struct Guarded {
    keeper: Keeper<FileDisk>,
}

impl Guarded {
    /// The very first start. It never replaces a file that is there.
    pub fn create(path: &Path, owner: Id, genesis: Block) -> io::Result<Guarded> {
        Guarded::made(Keeper::create(none_there(path)?, owner, genesis))
    }

    /// Every later start. On `Lost`, stay silent: there is no safe default.
    pub fn open(path: &Path, owner: Id) -> Result<Guarded, Lost> {
        // `Keeper::open` gives no disk back when it fails, so a missing file is told here.
        if let Err(e) = fs::metadata(path) {
            return Err(Lost::Io(e));
        }
        match Keeper::open(FileDisk::new(path), owner) {
            Ok(keeper) => Ok(Guarded { keeper }),
            Err(keeper::Lost::Disk) => Err(Lost::Io(io::Error::from(io::ErrorKind::Other))),
            Err(keeper::Lost::Unreadable) => Err(Lost::Unreadable),
            Err(keeper::Lost::WrongOwner) => Err(Lost::WrongOwner),
        }
    }

    /// After the record was lost. `from` has to be later than every slot that this validator ever
    /// sent a vote in: the proof rests on it, and no program can check it.
    pub fn resume(path: &Path, owner: Id, from: Slot) -> io::Result<Guarded> {
        Guarded::made(Keeper::resume(none_there(path)?, owner, from))
    }

    fn made(mut keeper: Keeper<FileDisk>) -> io::Result<Guarded> {
        if keeper.is_broken() { Err(why(&mut keeper)) } else { Ok(Guarded { keeper }) }
    }

    pub fn root(&self) -> Slot {
        self.keeper.root()
    }

    /// Decides. Nothing may be sent yet.
    pub fn handle(&mut self, event: Event) {
        self.keeper.handle(event);
    }

    /// Makes the disk hold the votes since the last commit, and returns them to be sent. One sync
    /// serves them all. After an error the validator stays silent until it is opened again.
    pub fn commit(&mut self) -> io::Result<Vec<Vote>> {
        self.keeper.commit().ok_or_else(|| why(&mut self.keeper))
    }

    /// All that it remembers, for a program around it that keeps its own copy.
    pub fn facts(&self) -> Vec<Fact> {
        self.keeper.facts()
    }

    pub fn journal_size(&self) -> u64 {
        self.keeper.disk.size()
    }
}

/// `Guarded`, for a program that signs and sends: it decides or it looks on, for good, and only votes
/// of `Answer::Send` may be signed.
pub struct Linked {
    link: Link<FileDisk>,
}

impl Linked {
    pub fn new(journal: Guarded, decides: bool) -> Linked {
        Linked { link: Link::new(journal.keeper, decides) }
    }

    pub fn root(&self) -> Slot {
        self.link.keeper().root()
    }

    pub fn journal_size(&self) -> u64 {
        self.link.keeper().disk.size()
    }

    /// Takes an event in. Votes that it may bring wait for the next `answer`.
    pub fn tell(&mut self, event: Event) {
        self.link.tell(event);
    }

    /// `Answer::Silent` comes out as the error of the disk. It stays silent until it is opened again.
    pub fn answer(&mut self, event: Event) -> io::Result<Answer> {
        match self.link.answer(event) {
            Answer::Silent => Err(match &self.link.keeper().disk.error {
                Some(e) => io::Error::new(e.kind(), e.to_string()),
                None => io::Error::other("the journal refused a write before"),
            }),
            answer => Ok(answer),
        }
    }
}

fn none_there(path: &Path) -> io::Result<FileDisk> {
    if fs::exists(path)? {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    Ok(FileDisk::new(path))
}

fn why(keeper: &mut Keeper<FileDisk>) -> io::Error {
    keeper.disk.error.take().unwrap_or(io::Error::from(io::ErrorKind::Other))
}
