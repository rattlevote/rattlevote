//! What to vote for: events in, votes out. No clock, no network, no disk. The tags [R..] are those
//! of RULES.md.

use std::collections::VecDeque;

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

const SKIP: u8 = 1;
const FINALIZE: u8 = 2;
const SKIP_FALLBACK: u8 = 4;
const SHRED: u8 = 8;

/// All that is known of one slot.
#[derive(Clone, Default)]
struct Cell {
    flags: u8,
    notarized: Option<Id>,
    notar_fallbacks: Vec<Id>,
    certified: Vec<Id>,
    ready: Vec<Block>,
}

impl Cell {
    fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    fn voted(&self) -> bool {
        self.notarized.is_some() || self.has(SKIP)
    }

    fn spoiled(&self) -> bool {
        self.has(SKIP | SKIP_FALLBACK) || !self.notar_fallbacks.is_empty()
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

fn starts_window(slot: Slot) -> bool {
    slot % 4 == 0 || slot == 1
}

impl Voter {
    /// A validator that knows of no vote and casts none before `root`.
    pub fn blank(root: Slot) -> Voter {
        Voter { root, cells: VecDeque::new(), pending: Vec::new(), facts: Vec::new() }
    }

    /// [R21] The genesis block counts as voted for and certified.
    pub fn start(genesis: Block) -> Voter {
        let mut voter = Voter::blank(genesis.slot);
        voter.learn(Fact::Voted(Vote::Notarize(genesis)));
        voter.learn(Fact::Certified(genesis));
        voter
    }

    pub fn root(&self) -> Slot {
        self.root
    }

    /// The facts since the last call, for the journal.
    pub fn take_facts(&mut self) -> Vec<Fact> {
        std::mem::take(&mut self.facts)
    }

    /// The whole history, as facts that rebuild it.
    pub fn all_facts(&self) -> Vec<Fact> {
        let mut facts = vec![Fact::Rooted(self.root)];
        let mut slot = self.root;
        for cell in &self.cells {
            let mut votes = Vec::new();
            cell_votes(slot, cell, &mut votes);
            facts.extend(votes.into_iter().map(Fact::Voted));
            facts.extend(cell.certified.iter().map(|&id| Fact::Certified(Block { slot, id })));
            facts.extend(cell.ready.iter().map(|&parent| Fact::Ready(slot, parent)));
            slot += 1;
        }
        facts
    }

    /// Puts a fact of the journal back. Returns false if it makes no sense here.
    pub fn recall(&mut self, fact: Fact) -> bool {
        let slot = match fact {
            Fact::Voted(vote) => vote.slot(),
            Fact::Certified(block) => block.slot,
            Fact::Ready(slot, _) => slot,
            Fact::Rooted(slot) => {
                if slot < self.root {
                    return false;
                }
                self.set_root(slot);
                return true;
            }
        };
        if !self.in_reach(slot) {
            return false;
        }
        self.apply(fact);
        true
    }

    fn in_reach(&self, slot: Slot) -> bool {
        slot >= self.root && slot - self.root < REACH
    }

    fn cell(&self, slot: Slot) -> Option<&Cell> {
        if slot < self.root {
            return None;
        }
        usize::try_from(slot - self.root).ok().and_then(|at| self.cells.get(at))
    }

    /// The slot has to be in reach.
    fn cell_mut(&mut self, slot: Slot) -> &mut Cell {
        let at = (slot - self.root) as usize;
        while self.cells.len() <= at {
            self.cells.push_back(Cell::default());
        }
        &mut self.cells[at]
    }

    fn apply(&mut self, fact: Fact) {
        match fact {
            Fact::Voted(vote) => {
                let cell = self.cell_mut(vote.slot());
                match vote {
                    Vote::Notarize(b) => cell.notarized = Some(b.id),
                    Vote::Skip(_) => cell.flags |= SKIP,
                    Vote::Finalize(_) => cell.flags |= FINALIZE,
                    Vote::NotarFallback(b) => cell.notar_fallbacks.push(b.id),
                    Vote::SkipFallback(_) => cell.flags |= SKIP_FALLBACK,
                }
            }
            Fact::Certified(b) => {
                let cell = self.cell_mut(b.slot);
                if !cell.certified.contains(&b.id) {
                    cell.certified.push(b.id);
                }
            }
            Fact::Ready(slot, parent) => {
                let cell = self.cell_mut(slot);
                if !cell.ready.contains(&parent) {
                    cell.ready.push(parent);
                }
            }
            Fact::Rooted(slot) => self.set_root(slot),
        }
    }

    fn learn(&mut self, fact: Fact) {
        self.apply(fact);
        self.facts.push(fact);
    }

    /// [R5]
    fn cast(&mut self, vote: Vote, out: &mut Vec<Vote>) {
        self.learn(Fact::Voted(vote));
        out.push(vote);
    }

    fn voted(&self, slot: Slot) -> bool {
        self.cell(slot).is_some_and(Cell::voted)
    }

    fn voted_for(&self, block: Block) -> bool {
        self.cell(block.slot).is_some_and(|c| c.notarized == Some(block.id))
    }

    /// [R6]
    fn try_final(&mut self, block: Block, out: &mut Vec<Vote>) {
        let may = self.cell(block.slot).is_some_and(|c| {
            c.notarized == Some(block.id)
                && !c.has(FINALIZE)
                && !c.spoiled()
                && c.certified.contains(&block.id)
        });
        if may {
            self.cast(Vote::Finalize(block.slot), out);
        }
    }

    /// [R7] Says whether it voted for the block.
    fn try_notar(&mut self, block: Block, parent: Block, out: &mut Vec<Vote>) -> bool {
        if self.voted(block.slot) {
            return false;
        }
        let fits = if starts_window(block.slot) {
            self.cell(block.slot).is_some_and(|c| c.ready.contains(&parent))
        } else {
            parent.slot.checked_add(1) == Some(block.slot) && self.voted_for(parent)
        };
        if fits {
            self.cast(Vote::Notarize(block), out);
            self.try_final(block, out);
        }
        fits
    }

    /// [R8]
    fn check_pending(&mut self, out: &mut Vec<Vote>) {
        let waiting = std::mem::take(&mut self.pending);
        for &(block, parent) in &waiting {
            self.try_notar(block, parent, out);
        }
        // A block of a slot that has its first vote can't be voted for any more.
        self.pending = waiting.into_iter().filter(|q| !self.voted(q.0.slot)).collect();
    }

    /// [R9]
    fn skip_window(&mut self, slot: Slot, out: &mut Vec<Vote>) {
        let first = slot / 4 * 4;
        for at in 0..4 {
            let Some(k) = first.checked_add(at) else { return };
            if k >= self.root && !self.voted(k) {
                self.cast(Vote::Skip(k), out);
            }
        }
    }

    fn set_root(&mut self, root: Slot) {
        let gone = usize::try_from(root - self.root).unwrap_or(usize::MAX).min(self.cells.len());
        for _ in 0..gone {
            self.cells.pop_front();
        }
        self.root = root;
        self.pending.retain(|q| q.0.slot > root);
    }

    /// One event. The votes to send are added to `out`, in the order in which they were cast.
    pub fn handle(&mut self, event: Event, out: &mut Vec<Vote>) {
        let slot = match event {
            Event::Replayed { block, .. } | Event::Notarized(block) | Event::SafeToNotar(block) => {
                block.slot
            }
            Event::ParentReady { slot, .. }
            | Event::Timeout(slot)
            | Event::LeaderTimeout(slot)
            | Event::FirstShred(slot)
            | Event::SafeToSkip(slot)
            | Event::Rooted(slot) => slot,
            Event::Standstill(slot) => return self.standstill(slot, out),
        };
        // [R10]
        if slot <= self.root {
            return;
        }
        if let Event::Rooted(_) = event {
            // [R19] Facts about older slots are of no use any more.
            self.learn(Fact::Rooted(slot));
            return;
        }
        if !self.in_reach(slot) {
            return;
        }
        match event {
            // [R11]
            Event::Replayed { block, parent } => {
                if self.try_notar(block, parent, out) {
                    self.check_pending(out);
                } else if !self.voted(slot) {
                    let at = self.pending.partition_point(|q| q.0.slot <= slot);
                    // The same block twice changes nothing.
                    if !self.pending.contains(&(block, parent)) {
                        self.pending.insert(at, (block, parent));
                    }
                }
            }
            // [R12]
            Event::Notarized(block) => {
                if !self.cell(slot).is_some_and(|c| c.certified.contains(&block.id)) {
                    self.learn(Fact::Certified(block));
                }
                self.try_final(block, out);
            }
            // [R13]
            Event::ParentReady { parent, .. } => {
                if !self.cell(slot).is_some_and(|c| c.ready.contains(&parent)) {
                    self.learn(Fact::Ready(slot, parent));
                }
                self.check_pending(out);
            }
            // [R14]
            Event::Timeout(_) => {
                if !self.voted(slot) {
                    self.skip_window(slot, out);
                }
            }
            // [R15]
            Event::LeaderTimeout(_) => {
                if !self.cell(slot).is_some_and(|c| c.voted() || c.has(SHRED)) {
                    self.skip_window(slot, out);
                }
            }
            Event::FirstShred(_) => self.cell_mut(slot).flags |= SHRED,
            // [R16]
            Event::SafeToNotar(block) => {
                self.skip_window(slot, out);
                let done = self
                    .cell(slot)
                    .is_some_and(|c| c.has(FINALIZE) || c.notar_fallbacks.contains(&block.id));
                if !done {
                    self.cast(Vote::NotarFallback(block), out);
                }
            }
            // [R17]
            Event::SafeToSkip(_) => {
                self.skip_window(slot, out);
                if !self.cell(slot).is_some_and(|c| c.has(FINALIZE | SKIP_FALLBACK)) {
                    self.cast(Vote::SkipFallback(slot), out);
                }
            }
            Event::Rooted(_) | Event::Standstill(_) => {}
        }
    }

    /// [R18] Old votes, sent again by order of slot.
    fn standstill(&self, after: Slot, out: &mut Vec<Vote>) {
        if after < self.root {
            return;
        }
        let mut slot = self.root;
        for cell in &self.cells {
            if slot > after {
                cell_votes(slot, cell, out);
            }
            slot += 1;
        }
    }
}

fn cell_votes(slot: Slot, cell: &Cell, out: &mut Vec<Vote>) {
    if let Some(id) = cell.notarized {
        out.push(Vote::Notarize(Block { slot, id }));
    }
    if cell.has(SKIP) {
        out.push(Vote::Skip(slot));
    }
    if cell.has(FINALIZE) {
        out.push(Vote::Finalize(slot));
    }
    for &id in &cell.notar_fallbacks {
        out.push(Vote::NotarFallback(Block { slot, id }));
    }
    if cell.has(SKIP_FALLBACK) {
        out.push(Vote::SkipFallback(slot));
    }
}
