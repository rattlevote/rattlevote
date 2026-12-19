//! The voter and its journal. Votes come out of `commit` alone, once the disk holds them.

use std::io;
use std::path::Path;

use crate::journal::{Journal, Lost};
use crate::voter::{Block, Event, Id, Slot, Vote, Voter};

pub struct Guarded {
    voter: Voter,
    journal: Journal,
    /// Facts that no record holds yet.
    facts: Vec<crate::voter::Fact>,
    waiting: Vec<Vote>,
    /// A vote was cast since the last commit.
    cast: bool,
    /// The disk refused something, so nobody knows what it holds.
    broken: bool,
}

impl Guarded {
    fn new(voter: Voter, journal: Journal) -> Guarded {
        Guarded { voter, journal, facts: Vec::new(), waiting: Vec::new(), cast: false, broken: false }
    }

    /// The very first start.
    pub fn create(path: &Path, owner: Id, genesis: Block) -> io::Result<Guarded> {
        let mut voter = Voter::start(genesis);
        voter.take_facts();
        let journal = Journal::create(path, owner, &voter)?;
        Ok(Guarded::new(voter, journal))
    }

    /// Every later start. On `Lost`, stay silent: there is no safe default.
    pub fn open(path: &Path, owner: Id) -> Result<Guarded, Lost> {
        let (journal, mut voter) = Journal::open(path, owner)?;
        voter.take_facts();
        Ok(Guarded::new(voter, journal))
    }

    /// After the record was lost. `from` has to be later than every slot that this validator ever
    /// sent a vote in: the proof rests on it, and no program can check it.
    pub fn resume(path: &Path, owner: Id, from: Slot) -> io::Result<Guarded> {
        let voter = Voter::blank(from);
        let journal = Journal::create(path, owner, &voter)?;
        Ok(Guarded::new(voter, journal))
    }

    pub fn root(&self) -> Slot {
        self.voter.root()
    }

    /// Decides. Nothing may be sent yet.
    pub fn handle(&mut self, event: Event) {
        if self.broken {
            return;
        }
        let before = self.waiting.len();
        self.voter.handle(event, &mut self.waiting);
        self.facts.extend(self.voter.take_facts());
        // Votes sent again at a standstill may be among those that wait, or be old: neither needs
        // more than the sync that a commit makes when something new was cast.
        if self.waiting.len() > before && !matches!(event, Event::Standstill(_)) {
            self.cast = true;
        }
    }

    /// Makes the disk hold the votes since the last commit, and returns them to be sent. One sync
    /// serves them all. After an error the validator stays silent until it is opened again.
    pub fn commit(&mut self) -> io::Result<Vec<Vote>> {
        if self.broken {
            return Err(io::Error::from(io::ErrorKind::Other));
        }
        if self.cast {
            if let Err(e) = self.save() {
                self.broken = true;
                self.waiting.clear();
                return Err(e);
            }
            self.cast = false;
        }
        Ok(std::mem::take(&mut self.waiting))
    }

    fn save(&mut self) -> io::Result<()> {
        if self.journal.is_large() {
            self.journal.compact(&self.voter)?;
        } else {
            self.journal.append(&self.facts)?;
            self.journal.sync()?;
        }
        self.facts.clear();
        Ok(())
    }

    pub fn journal_size(&self) -> u64 {
        self.journal.size()
    }
}
