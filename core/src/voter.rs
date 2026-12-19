//! What to vote for: events in, votes out. No clock, no network, no disk. The tags [R..] are those
//! of RULES.md.
//!
//! Made by voter/to_rust.py from voter/src/lib.rt, where this code is proved. Change it there.

use std::collections::VecDeque;
use std::mem;

pub type Slot = u64;
pub type Id = [u8; 32];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Block {
    pub slot: Slot,
    pub id: Id,
}

/// [R1]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vote {
    Notarize(Block),
    Skip(Slot),
    Finalize(Slot),
    NotarFallback(Block),
    SkipFallback(Slot),
}

impl Vote {
    pub fn slot(&self) -> Slot {
        match self {
            Vote::Notarize(b) | Vote::NotarFallback(b) => b.slot,
            Vote::Skip(k) | Vote::Finalize(k) | Vote::SkipFallback(k) => *k,
        }
    }
}

/// [R2] `restart` is not here: it is `Guarded::open`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Replayed { block: Block, parent: Block },
    Notarized(Block),
    ParentReady { slot: Slot, parent: Block },
    Timeout(Slot),
    LeaderTimeout(Slot),
    FirstShred(Slot),
    SafeToNotar(Block),
    SafeToSkip(Slot),
    Standstill(Slot),
    Rooted(Slot),
}

/// Something that the history has to remember.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fact {
    Voted(Vote),
    Certified(Block),
    Ready(Slot, Block),
    Rooted(Slot),
}

/// Slots further ahead of the root than this are ignored: about 11 hours. It bounds the memory, and
/// to ignore an event is always safe. (The specification and Agave have no such limit.)
pub const REACH: Slot = 100_000;

/// All that is known of one slot.
#[derive(Clone)]
struct Cell {
    chosen: Option<Id>,
    skipped: bool,
    finalized: bool,
    rescued: bool,
    shred: bool,
    fallbacks: Vec<Id>,
    certified: Vec<Id>,
    ready: Vec<Block>,
}

fn same_id(a: &Id, b: &Id) -> bool {
    a == b
}

fn same_block(a: &Block, b: &Block) -> bool {
    a.slot == b.slot && same_id(&a.id, &b.id)
}

fn has_id(ids: &Vec<Id>, id: &Id) -> bool {
    for x in ids {
        if same_id(id, x) {
            return true;
        }
    }
    false
}

fn has_block(blocks: &Vec<Block>, block: &Block) -> bool {
    for x in blocks {
        if same_block(block, x) {
            return true;
        }
    }
    false
}

fn starts_window(slot: Slot) -> bool {
    slot % 4 == 0 || slot == 1
}

fn is(chosen: &Option<Id>, id: &Id) -> bool {
    match chosen {
        Some(x) => same_id(x, id),
        None => false,
    }
}

impl Cell {
    fn blank() -> Cell {
        Cell {
            chosen: None,
            skipped: false,
            finalized: false,
            rescued: false,
            shred: false,
            fallbacks: Vec::new(),
            certified: Vec::new(),
            ready: Vec::new(),
        }
    }

    fn voted(&self) -> bool {
        self.chosen.is_some() || self.skipped
    }

    fn spoiled(&self) -> bool {
        self.skipped || self.rescued || !self.fallbacks.is_empty()
    }

    /// The cell of a vote's slot, after the vote.
    fn mark(&mut self, vote: &Vote) {
        match vote {
            Vote::Notarize(b) => self.chosen = Some(b.id),
            Vote::Skip(_) => self.skipped = true,
            Vote::Finalize(_) => self.finalized = true,
            Vote::NotarFallback(b) => self.fallbacks.push(b.id),
            Vote::SkipFallback(_) => self.rescued = true,
        }
    }
}

#[derive(Clone)]
pub struct Voter {
    root: Slot,
    /// The slots from the root on; those past the end are blank.
    cells: VecDeque<Cell>,
    /// Blocks that wait for their parent, in order of slot.
    pending: Vec<(Block, Block)>,
    /// What changed in the history since `take_facts`.
    facts: Vec<Fact>,
}

impl Voter {
    /// A validator that knows of no vote and casts none before `root`.
    pub fn blank(root: Slot) -> Voter {
        Voter { root, cells: VecDeque::new(), pending: Vec::new(), facts: Vec::new() }
    }

    pub fn root(&self) -> Slot {
        self.root
    }

    fn cell(&self, slot: Slot) -> Option<&Cell> {
        if slot < self.root {
            return None;
        }
        self.cells.get((slot - self.root) as usize)
    }

    fn voted(&self, slot: Slot) -> bool {
        match self.cell(slot) {
            Some(c) => c.voted(),
            None => false,
        }
    }

    /// Makes cells up to this slot's.
    fn grow(&mut self, slot: Slot) {
        let at = (slot - self.root) as usize;
        while self.cells.len() <= at {
            self.cells.push_back(Cell::blank());
        }
    }

    /// [R21] The genesis block counts as voted for and certified.
    pub fn start(genesis: Block) -> Voter {
        let mut voter = Voter::blank(genesis.slot);
        let vote = Vote::Notarize(genesis);
        voter.remember(&vote);
        voter.facts.push(Fact::Voted(vote));
        if voter.certify(&genesis) {
            voter.facts.push(Fact::Certified(genesis));
        }
        voter
    }

    /// The facts since the last call, for the journal.
    pub fn take_facts(&mut self) -> Vec<Fact> {
        mem::take(&mut self.facts)
    }

    fn remember(&mut self, vote: &Vote) {
        let slot = vote.slot();
        self.grow(slot);
        self.cells[(slot - self.root) as usize].mark(vote);
    }

    /// Says whether this is new.
    fn certify(&mut self, block: &Block) -> bool {
        if let Some(c) = self.cell(block.slot) {
            if has_id(&c.certified, &block.id) {
                return false;
            }
        }
        self.grow(block.slot);
        self.cells[(block.slot - self.root) as usize].certified.push(block.id);
        true
    }

    /// Says whether this is new.
    fn prepare(&mut self, slot: Slot, parent: &Block) -> bool {
        if let Some(c) = self.cell(slot) {
            if has_block(&c.ready, parent) {
                return false;
            }
        }
        self.grow(slot);
        self.cells[(slot - self.root) as usize].ready.push(*parent);
        true
    }

    fn see_shred(&mut self, slot: Slot) {
        self.grow(slot);
        self.cells[(slot - self.root) as usize].shred = true;
    }

    /// [R5]
    fn cast(&mut self, vote: Vote, out: &mut Vec<Vote>) {
        self.remember(&vote);
        self.facts.push(Fact::Voted(vote));
        out.push(vote);
    }

    /// [R6]
    fn try_final(&mut self, block: &Block, out: &mut Vec<Vote>) {
        let may = match self.cell(block.slot) {
            Some(c) => {
                is(&c.chosen, &block.id)
                    && !c.finalized
                    && !c.spoiled()
                    && has_id(&c.certified, &block.id)
            }
            None => false,
        };
        if may {
            self.cast(Vote::Finalize(block.slot), out);
        }
    }

    /// [R7]
    fn may_notar(&self, block: &Block, parent: &Block) -> bool {
        if self.voted(block.slot) {
            return false;
        }
        if starts_window(block.slot) {
            return match self.cell(block.slot) {
                Some(c) => has_block(&c.ready, parent),
                None => false,
            };
        }
        if parent.slot >= block.slot || block.slot - parent.slot != 1 {
            return false;
        }
        match self.cell(parent.slot) {
            Some(c) => is(&c.chosen, &parent.id),
            None => false,
        }
    }

    /// Says whether it voted for the block.
    fn try_notar(&mut self, block: &Block, parent: &Block, out: &mut Vec<Vote>) -> bool {
        if !self.may_notar(block, parent) {
            return false;
        }
        self.cast(Vote::Notarize(*block), out);
        self.try_final(block, out);
        true
    }

    /// [R8]
    fn check_pending(&mut self, out: &mut Vec<Vote>) {
        for i in 0..self.pending.len() {
            let (block, parent) = self.pending[i];
            self.try_notar(&block, &parent, out);
        }
        // A block of a slot that has its first vote can't be voted for any more.
        let waiting = mem::take(&mut self.pending);
        for q in waiting {
            if !self.voted(q.0.slot) {
                self.pending.push(q);
            }
        }
    }

    /// Behind the blocks of its slot and of earlier slots. The same block twice changes nothing.
    fn wait(&mut self, block: Block, parent: Block) {
        let mut at = 0;
        while at < self.pending.len() && self.pending[at].0.slot <= block.slot {
            if same_block(&block, &self.pending[at].0) && same_block(&parent, &self.pending[at].1) {
                return;
            }
            at += 1;
        }
        self.pending.insert(at, (block, parent));
    }

    fn try_skip(&mut self, slot: Slot, out: &mut Vec<Vote>) {
        if slot >= self.root && !self.voted(slot) {
            self.cast(Vote::Skip(slot), out);
        }
    }

    /// [R9]
    fn skip_window(&mut self, slot: Slot, out: &mut Vec<Vote>) {
        let first = slot / 4 * 4;
        self.try_skip(first, out);
        self.try_skip(first + 1, out);
        self.try_skip(first + 2, out);
        self.try_skip(first + 3, out);
    }

    /// [R19]
    fn set_root(&mut self, root: Slot) {
        let mut gone = root - self.root;
        while gone > 0 && !self.cells.is_empty() {
            self.cells.pop_front();
            gone -= 1;
        }
        let waiting = mem::take(&mut self.pending);
        self.root = root;
        for q in waiting {
            if q.0.slot > root {
                self.pending.push(q);
            }
        }
    }

    /// The whole history, as facts that rebuild it.
    pub fn all_facts(&self) -> Vec<Fact> {
        let mut facts = Vec::new();
        facts.push(Fact::Rooted(self.root));
        for i in 0..self.cells.len() {
            let slot = self.root + i as Slot;
            let cell = &self.cells[i];
            let mut votes = Vec::new();
            cell_votes(slot, cell, &mut votes);
            for vote in votes {
                facts.push(Fact::Voted(vote));
            }
            for &id in &cell.certified {
                facts.push(Fact::Certified(Block { slot, id }));
            }
            for &parent in &cell.ready {
                facts.push(Fact::Ready(slot, parent));
            }
        }
        facts
    }

    /// Puts a fact of the journal back. Returns false if it makes no sense here.
    pub fn recall(&mut self, fact: Fact) -> bool {
        match fact {
            Fact::Voted(vote) => {
                if !self.in_reach(vote.slot()) {
                    return false;
                }
                self.remember(&vote);
            }
            Fact::Certified(block) => {
                if !self.in_reach(block.slot) {
                    return false;
                }
                self.certify(&block);
            }
            Fact::Ready(slot, parent) => {
                if !self.in_reach(slot) {
                    return false;
                }
                self.prepare(slot, &parent);
            }
            Fact::Rooted(slot) => {
                if slot < self.root {
                    return false;
                }
                self.set_root(slot);
            }
        }
        true
    }

    fn in_reach(&self, slot: Slot) -> bool {
        slot >= self.root && slot - self.root < REACH
    }

    /// [R10] Settled, or too far ahead.
    fn ignores(&self, slot: Slot) -> bool {
        slot <= self.root || slot - self.root >= REACH
    }

    /// [R11]
    fn on_replayed(&mut self, block: Block, parent: Block, out: &mut Vec<Vote>) {
        if self.try_notar(&block, &parent, out) {
            self.check_pending(out);
            return;
        }
        if !self.voted(block.slot) {
            self.wait(block, parent);
        }
    }

    /// [R12]
    fn on_notarized(&mut self, block: Block, out: &mut Vec<Vote>) {
        if self.certify(&block) {
            self.facts.push(Fact::Certified(block));
        }
        self.try_final(&block, out);
    }

    /// [R13]
    fn on_parent_ready(&mut self, slot: Slot, parent: Block, out: &mut Vec<Vote>) {
        if self.prepare(slot, &parent) {
            self.facts.push(Fact::Ready(slot, parent));
        }
        self.check_pending(out);
    }

    /// [R14]
    fn on_timeout(&mut self, slot: Slot, out: &mut Vec<Vote>) {
        if !self.voted(slot) {
            self.skip_window(slot, out);
        }
    }

    /// [R15]
    fn on_leader_timeout(&mut self, slot: Slot, out: &mut Vec<Vote>) {
        let stays = match self.cell(slot) {
            Some(c) => c.voted() || c.shred,
            None => false,
        };
        if !stays {
            self.skip_window(slot, out);
        }
    }

    /// [R16]
    fn on_safe_to_notar(&mut self, block: Block, out: &mut Vec<Vote>) {
        self.skip_window(block.slot, out);
        let done = match self.cell(block.slot) {
            Some(c) => c.finalized || has_id(&c.fallbacks, &block.id),
            None => false,
        };
        if !done {
            self.cast(Vote::NotarFallback(block), out);
        }
    }

    /// [R17]
    fn on_safe_to_skip(&mut self, slot: Slot, out: &mut Vec<Vote>) {
        self.skip_window(slot, out);
        let done = match self.cell(slot) {
            Some(c) => c.finalized || c.rescued,
            None => false,
        };
        if !done {
            self.cast(Vote::SkipFallback(slot), out);
        }
    }

    /// [R18] Old votes, sent again by order of slot.
    fn on_standstill(&self, after: Slot, out: &mut Vec<Vote>) {
        if after < self.root {
            return;
        }
        for i in 0..self.cells.len() {
            let slot = self.root + i as Slot;
            if slot > after {
                cell_votes(slot, &self.cells[i], out);
            }
        }
    }

    /// One event. The votes to send are added to `out`, in the order in which they were cast.
    pub fn handle(&mut self, event: Event, out: &mut Vec<Vote>) {
        match event {
            Event::Replayed { block, parent } => {
                if !self.ignores(block.slot) {
                    self.on_replayed(block, parent, out);
                }
                return;
            }
            Event::Notarized(block) => {
                if !self.ignores(block.slot) {
                    self.on_notarized(block, out);
                }
                return;
            }
            Event::ParentReady { slot, parent } => {
                if !self.ignores(slot) {
                    self.on_parent_ready(slot, parent, out);
                }
                return;
            }
            Event::Timeout(slot) => {
                if !self.ignores(slot) {
                    self.on_timeout(slot, out);
                }
                return;
            }
            Event::LeaderTimeout(slot) => {
                if !self.ignores(slot) {
                    self.on_leader_timeout(slot, out);
                }
                return;
            }
            Event::FirstShred(slot) => {
                if !self.ignores(slot) {
                    self.see_shred(slot);
                }
                return;
            }
            Event::SafeToNotar(block) => {
                if !self.ignores(block.slot) {
                    self.on_safe_to_notar(block, out);
                }
                return;
            }
            Event::SafeToSkip(slot) => {
                if !self.ignores(slot) {
                    self.on_safe_to_skip(slot, out);
                }
                return;
            }
            Event::Standstill(slot) => {
                self.on_standstill(slot, out);
                return;
            }
            Event::Rooted(slot) => {
                // Facts about older slots are of no use any more.
                if slot > self.root {
                    self.set_root(slot);
                    self.facts.push(Fact::Rooted(slot));
                }
                return;
            }
        }
    }
}

fn cell_votes(slot: Slot, cell: &Cell, out: &mut Vec<Vote>) {
    if let Some(id) = cell.chosen {
        out.push(Vote::Notarize(Block { slot, id }));
    }
    if cell.skipped {
        out.push(Vote::Skip(slot));
    }
    if cell.finalized {
        out.push(Vote::Finalize(slot));
    }
    for &id in &cell.fallbacks {
        out.push(Vote::NotarFallback(Block { slot, id }));
    }
    if cell.rescued {
        out.push(Vote::SkipFallback(slot));
    }
}

/// All the votes for these events, from the genesis block on: what `Voter` is proved by.
pub fn replay(genesis: Block, events: Vec<Event>) -> Vec<Vote> {
    let mut voter = Voter::start(genesis);
    let mut votes = Vec::new();
    for event in events {
        let mut out = Vec::new();
        voter.handle(event, &mut out);
        votes.append(&mut out);
    }
    votes
}
