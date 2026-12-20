//! What the program around the voter may do with its answers: what to do at the start, which votes may
//! be signed, and whether two answers are the same.
//!
//! Made by voter/to_rust.py from link/src/lib.rt, where this code is proved. Change it there.

use crate::keeper::{Disk, Keeper};
use crate::voter::{Block, Event, Id, Vote};

/// What to do with a validator's journal when the program starts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Start {
    /// Nobody asked for Rattlevote.
    Off,
    /// Open the journal that is there, and vote from it.
    Decide,
    /// Make the first journal of a validator that never voted.
    DecideFirst,
    /// Look on, and send nothing.
    Watch,
    /// Vote nothing, and say why.
    Refuse,
}

/// `decide` and `watch` are what was asked for; `journal`: there is one; `first`: whoever runs the
/// validator says that it never voted.
pub fn start(decide: bool, watch: bool, journal: bool, first: bool) -> Start {
    if decide && watch {
        return Start::Refuse;
    }
    if watch {
        return Start::Watch;
    }
    if !decide {
        return Start::Off;
    }
    if journal {
        return Start::Decide;
    }
    if first { Start::DecideFirst } else { Start::Refuse }
}

/// What comes of an event. Only the votes of `Send` may be signed.
#[derive(Clone)]
pub enum Answer {
    /// The disk holds these votes.
    Send(Vec<Vote>),
    /// What it would have voted, from one that looks on.
    Say(Vec<Vote>),
    /// The disk refused something: no vote, now or later.
    Silent,
}

/// A voter with its journal, and what it is there for: to decide, or to look on.
#[derive(Clone)]
pub struct Link<D> {
    keeper: Keeper<D>,
    decides: bool,
}

impl<D: Disk> Link<D> {
    pub fn new(keeper: Keeper<D>, decides: bool) -> Link<D> {
        Link { keeper, decides }
    }

    /// To look at, not to use: votes come out of `answer` alone.
    pub fn keeper(&self) -> &Keeper<D> {
        &self.keeper
    }

    /// The voter hears of something, and nothing comes out yet.
    pub fn tell(&mut self, event: Event) {
        self.keeper.handle(event);
    }

    /// The voter hears of something, and what it decided is on the disk before it is given.
    pub fn answer(&mut self, event: Event) -> Answer {
        self.keeper.handle(event);
        let Some(votes) = self.keeper.commit() else { return Answer::Silent };
        if self.decides {
            return Answer::Send(votes);
        }
        Answer::Say(votes)
    }
}

/// All that may be signed for these events, from the genesis block on.
pub fn signed<D: Disk>(disk: D, owner: Id, genesis: Block, decides: bool, events: Vec<Event>) -> Vec<Vote> {
    let keeper = Keeper::create(disk, owner, genesis);
    let mut votes = Vec::new();
    if keeper.is_broken() {
        return votes;
    }
    let mut link = Link::new(keeper, decides);
    for event in events {
        match link.answer(event) {
            Answer::Send(mut sent) => votes.append(&mut sent),
            Answer::Say(_) => (),
            Answer::Silent => return votes,
        }
    }
    votes
}

fn same_bytes(a: &Id, b: &Id) -> bool {
    a == b
}

fn same_block(a: &Block, b: &Block) -> bool {
    a.slot == b.slot && same_bytes(&a.id, &b.id)
}

fn same_vote(a: &Vote, b: &Vote) -> bool {
    match (a, b) {
        (Vote::Notarize(x), Vote::Notarize(y)) => same_block(x, y),
        (Vote::NotarFallback(x), Vote::NotarFallback(y)) => same_block(x, y),
        (Vote::Skip(x), Vote::Skip(y)) => *x == *y,
        (Vote::Finalize(x), Vote::Finalize(y)) => *x == *y,
        (Vote::SkipFallback(x), Vote::SkipFallback(y)) => *x == *y,
        _ => false,
    }
}

/// The same votes in the same order. When it says yes, they are.
pub fn same_votes(ours: &[Vote], theirs: &[Vote]) -> bool {
    let mut rest = theirs;
    for x in ours {
        let Some((y, after)) = rest.split_first() else { return false };
        if !same_vote(x, y) {
            return false;
        }
        rest = after;
    }
    rest.len() == 0
}
