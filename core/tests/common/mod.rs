#![allow(dead_code)]
//! `specs/Spec.antt`, line by line: lists and no cleverness. And random events.

use votor_core::voter::*;

pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

pub fn block(slot: u64, n: u8) -> Block {
    Block { slot, id: [n; 32] }
}

pub const GENESIS: Block = Block { slot: 0, id: [0; 32] };

#[derive(Clone, Debug)]
pub struct History {
    pub root: Slot,
    pub cast: Vec<Vote>,
    pub certified: Vec<Block>,
    pub ready: Vec<(Slot, Block)>,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub now: History,
    pub disk: History,
    pub pending: Vec<(Block, Block)>,
    pub shreds: Vec<Slot>,
    pub out: Vec<Vote>,
}

fn opens(k: Slot, v: &Vote) -> bool {
    matches!(v, Vote::Notarize(b) if b.slot == k) || *v == Vote::Skip(k)
}

fn spoils(k: Slot, v: &Vote) -> bool {
    matches!(v, Vote::NotarFallback(b) if b.slot == k)
        || *v == Vote::Skip(k)
        || *v == Vote::SkipFallback(k)
}

impl Model {
    pub fn start(g: Block) -> Model {
        let h = History { root: g.slot, cast: vec![Vote::Notarize(g)], certified: vec![g], ready: vec![] };
        Model { now: h.clone(), disk: h, pending: vec![], shreds: vec![], out: vec![] }
    }

    fn cast_vote(&mut self, v: Vote) {
        self.now.cast.push(v);
        self.disk = self.now.clone();
        self.out.push(v);
    }

    fn voted(&self, k: Slot) -> bool {
        self.now.cast.iter().any(|v| opens(k, v))
    }

    fn its_over(&self, k: Slot) -> bool {
        self.now.cast.contains(&Vote::Finalize(k))
    }

    fn try_final(&mut self, b: Block) {
        if self.now.certified.contains(&b)
            && self.now.cast.contains(&Vote::Notarize(b))
            && !self.its_over(b.slot)
            && !self.now.cast.iter().any(|v| spoils(b.slot, v))
        {
            self.cast_vote(Vote::Finalize(b.slot));
        }
    }

    fn may_notarize(&self, b: Block, p: Block) -> bool {
        let fits = if b.slot % 4 == 0 || b.slot == 1 {
            self.now.ready.contains(&(b.slot, p))
        } else {
            p.slot + 1 == b.slot && self.now.cast.contains(&Vote::Notarize(p))
        };
        !self.voted(b.slot) && fits
    }

    fn try_notar(&mut self, b: Block, p: Block) {
        if self.may_notarize(b, p) {
            self.cast_vote(Vote::Notarize(b));
            self.pending.retain(|q| q.0.slot != b.slot);
            self.try_final(b);
        }
    }

    fn check_pending(&mut self) {
        for (b, p) in self.pending.clone() {
            self.try_notar(b, p);
        }
    }

    fn skip_window(&mut self, k: Slot) {
        for j in k / 4 * 4..k / 4 * 4 + 4 {
            if j >= self.now.root && !self.voted(j) {
                self.cast_vote(Vote::Skip(j));
            }
        }
    }

    pub fn restart(&mut self) {
        self.now = self.disk.clone();
        self.pending.clear();
        self.shreds.clear();
    }

    pub fn step(&mut self, e: Event) -> Vec<Vote> {
        self.out.clear();
        let root = self.now.root;
        match e {
            Event::Replayed { block: b, parent: p } if b.slot > root => {
                if self.may_notarize(b, p) {
                    self.try_notar(b, p);
                    self.check_pending();
                } else if !self.voted(b.slot) {
                    let at = self.pending.iter().position(|x| b.slot < x.0.slot);
                    self.pending.insert(at.unwrap_or(self.pending.len()), (b, p));
                }
            }
            Event::Notarized(b) if b.slot > root => {
                self.now.certified.push(b);
                self.try_final(b);
            }
            Event::ParentReady { slot, parent } if slot > root => {
                self.now.ready.push((slot, parent));
                self.check_pending();
            }
            Event::Timeout(k) if k > root => {
                if !self.voted(k) {
                    self.skip_window(k);
                }
            }
            Event::LeaderTimeout(k) if k > root => {
                if !self.voted(k) && !self.shreds.contains(&k) {
                    self.skip_window(k);
                }
            }
            Event::FirstShred(k) if k > root => self.shreds.push(k),
            Event::SafeToNotar(b) if b.slot > root => {
                self.skip_window(b.slot);
                if !self.its_over(b.slot) && !self.now.cast.contains(&Vote::NotarFallback(b)) {
                    self.cast_vote(Vote::NotarFallback(b));
                }
            }
            Event::SafeToSkip(k) if k > root => {
                self.skip_window(k);
                if !self.its_over(k) && !self.now.cast.contains(&Vote::SkipFallback(k)) {
                    self.cast_vote(Vote::SkipFallback(k));
                }
            }
            Event::Standstill(k) if k >= root => {
                self.out = self.now.cast.iter().copied().filter(|v| v.slot() > k).collect();
            }
            Event::Rooted(r) if r > root => {
                self.now.root = r;
                self.now.cast.retain(|v| v.slot() >= r);
                self.now.certified.retain(|b| b.slot >= r);
                self.now.ready.retain(|x| x.0 >= r);
                self.pending.retain(|q| q.0.slot > r);
                self.shreds.retain(|&k| k >= r);
            }
            _ => {}
        }
        self.out.clone()
    }
}

/// Events close enough to each other to collide often.
pub fn event(rng: &mut Rng, root: Slot) -> Event {
    let slot = root + rng.below(10);
    let b = block(slot, 1 + rng.below(2) as u8);
    let parent = match rng.below(6) {
        0 => block(slot.saturating_sub(2), 1),
        _ if slot <= 1 => GENESIS,
        n => block(slot - 1, if n == 1 { 2 } else { 1 }),
    };
    match rng.below(24) {
        0..7 => Event::Replayed { block: b, parent },
        7..11 => Event::Notarized(b),
        11..16 => {
            let slot = if rng.below(4) == 0 { slot } else { (slot / 4 * 4).max(1) };
            let parent = if slot <= 1 { GENESIS } else { block(slot - 1, 1 + (rng.below(5) == 0) as u8) };
            Event::ParentReady { slot, parent }
        }
        16 => Event::Timeout(slot),
        17 => Event::LeaderTimeout(slot),
        18 => Event::FirstShred(slot),
        19 => Event::SafeToNotar(b),
        20 => Event::SafeToSkip(slot),
        21 => Event::Standstill(slot),
        _ => Event::Rooted(root + rng.below(5)),
    }
}

/// The three promises of specs/Guard.antt.
pub fn clash(sent: &[Vote]) -> Option<(Vote, Vote)> {
    for v in sent {
        for w in sent {
            let bad = v.slot() == w.slot()
                && match (v, w) {
                    (Vote::Notarize(a), Vote::Notarize(b)) => a != b,
                    (Vote::Notarize(_), Vote::Skip(_)) => true,
                    (Vote::Finalize(_), Vote::Skip(_) | Vote::NotarFallback(_) | Vote::SkipFallback(_)) => true,
                    _ => false,
                };
            if bad {
                return Some((*v, *w));
            }
        }
    }
    None
}

pub fn sorted(mut votes: Vec<Vote>) -> Vec<Vote> {
    votes.sort_by_key(|v| format!("{:020} {v:?}", v.slot()));
    votes
}
