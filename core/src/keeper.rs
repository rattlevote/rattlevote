//! The journal, byte by byte, and the voter that waits for it: votes come out of `commit` alone, once
//! the disk holds them.
//!
//! Made by voter/to_rust.py from keeper/src/lib.rt, where this code is proved. Change it there.

use std::mem;

use crate::voter::{Block, Event, Fact, Id, Slot, Vote, Voter};

/// Past this size the file is written anew, with what is still of use.
const COMPACT_AT: u64 = 1 << 20;

const MAGIC: [u8; 8] = *b"VOTOR-J1";

/// The low bytes of a number, the lowest one first.
fn put_number(out: &mut Vec<u8>, number: u64, size: usize) {
    let mut n = number;
    for _ in 0..size {
        out.push((n % 256) as u8);
        n /= 256;
    }
}

fn put_id(out: &mut Vec<u8>, id: &Id) {
    for &b in id {
        out.push(b);
    }
}

fn put_slot(out: &mut Vec<u8>, tag: u8, slot: Slot) {
    out.push(tag);
    put_number(out, slot, 8);
}

fn put_block(out: &mut Vec<u8>, tag: u8, block: &Block) {
    put_slot(out, tag, block.slot);
    put_id(out, &block.id);
}

fn put_fact(out: &mut Vec<u8>, fact: &Fact) {
    match fact {
        Fact::Voted(Vote::Skip(k)) => put_slot(out, 1, *k),
        Fact::Voted(Vote::Finalize(k)) => put_slot(out, 2, *k),
        Fact::Voted(Vote::SkipFallback(k)) => put_slot(out, 3, *k),
        Fact::Rooted(k) => put_slot(out, 4, *k),
        Fact::Voted(Vote::Notarize(b)) => put_block(out, 5, b),
        Fact::Voted(Vote::NotarFallback(b)) => put_block(out, 6, b),
        Fact::Certified(b) => put_block(out, 7, b),
        Fact::Ready(k, b) => {
            put_slot(out, 8, *k);
            put_number(out, b.slot, 8);
            put_id(out, &b.id);
        }
    }
}

/// FNV-1a. It finds accidents, and not an attacker, who could write the file anyway.
fn checksum(seed: u64, bytes: &[u8]) -> u64 {
    let mut h = seed ^ 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// One record: its length, its facts, and a checksum over both and over all the records before it.
/// None if it would be too long for its length to fit.
fn new_record(chain: u64, facts: &Vec<Fact>) -> Option<(Vec<u8>, u64)> {
    let mut body = Vec::new();
    for fact in facts {
        put_fact(&mut body, fact);
    }
    if body.len() >= 1 << 32 {
        return None;
    }
    let mut out = Vec::new();
    put_number(&mut out, body.len() as u64, 4);
    out.append(&mut body);
    let sum = checksum(chain, &out);
    put_number(&mut out, sum, 8);
    Some((out, sum))
}

// Reading. Each of these gives what it read and the bytes after it, or None if the bytes don't start
// with such a thing.

fn get_number(bytes: &[u8], size: usize) -> Option<(u64, &[u8])> {
    if size == 0 {
        return Some((0, bytes));
    }
    let (&low, after) = bytes.split_first()?;
    let (high, rest) = get_number(after, size - 1)?;
    Some((low as u64 + 256 * high, rest))
}

fn get_block(bytes: &[u8]) -> Option<(Block, &[u8])> {
    let (slot, after) = get_number(bytes, 8)?;
    let (&id, rest) = after.split_first_chunk::<32>()?;
    Some((Block { slot, id }, rest))
}

fn get_fact(bytes: &[u8]) -> Option<(Fact, &[u8])> {
    let (&tag, after) = bytes.split_first()?;
    if tag == 0 || tag > 8 {
        return None;
    }
    if tag <= 4 {
        let (slot, rest) = get_number(after, 8)?;
        let fact = match tag {
            1 => Fact::Voted(Vote::Skip(slot)),
            2 => Fact::Voted(Vote::Finalize(slot)),
            3 => Fact::Voted(Vote::SkipFallback(slot)),
            _ => Fact::Rooted(slot),
        };
        return Some((fact, rest));
    }
    if tag == 8 {
        let (slot, after) = get_number(after, 8)?;
        let (block, rest) = get_block(after)?;
        return Some((Fact::Ready(slot, block), rest));
    }
    let (block, rest) = get_block(after)?;
    let fact = match tag {
        5 => Fact::Voted(Vote::Notarize(block)),
        6 => Fact::Voted(Vote::NotarFallback(block)),
        _ => Fact::Certified(block),
    };
    Some((fact, rest))
}

/// The facts that these bytes are, all of them.
fn get_facts(bytes: &[u8]) -> Option<Vec<Fact>> {
    let mut facts = Vec::new();
    let mut rest = bytes;
    while rest.len() > 0 {
        let (fact, after) = get_fact(rest)?;
        facts.push(fact);
        rest = after;
    }
    Some(facts)
}

/// A record, its checksum, and the bytes after it.
fn get_record(bytes: &[u8], chain: u64) -> Option<(Vec<Fact>, u64, &[u8])> {
    let (len, after) = get_number(bytes, 4)?;
    if len > after.len() as u64 {
        return None;
    }
    let len = len as usize;
    let (body, after) = after.split_at(len);
    let (sum, rest) = get_number(after, 8)?;
    let (checked, _) = bytes.split_at(4 + len);
    if checksum(chain, checked) != sum {
        return None;
    }
    let facts = get_facts(body)?;
    Some((facts, sum, rest))
}

/// What every file starts with: whose it is, under a checksum.
fn header(owner: &Id) -> (Vec<u8>, u64) {
    let mut out = Vec::new();
    for b in MAGIC {
        out.push(b);
    }
    put_id(&mut out, owner);
    let sum = checksum(0, &out);
    put_number(&mut out, sum, 8);
    (out, sum)
}

/// Why there is no history to vote from. The caller has to stay silent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lost {
    /// The disk refused something.
    Disk,
    /// The file is not a journal, or a record that votes may rest on is damaged.
    Unreadable,
    /// It is the journal of another validator.
    WrongOwner,
}

/// Puts the facts of a record back.
fn recall_all(voter: &mut Voter, facts: Vec<Fact>) -> bool {
    for fact in facts {
        if !voter.recall(fact) {
            return false;
        }
    }
    true
}

/// Every record ends with its checksum, which is all that is needed to check the next one. A power
/// cut can only spoil the last record, since the one before had its sync. With a good record after
/// the bad one, the disk lost votes that may have been sent.
fn good_record_after(bytes: &[u8], chain: u64) -> bool {
    // If it is the checksum itself that is bad, the next record was made with the right one.
    if let Some((len, _)) = get_number(bytes, 4) {
        if len < 1 << 32 && len + 12 < bytes.len() as u64 {
            let (bad, after) = bytes.split_at(4 + len as usize);
            let (_, after) = after.split_at(8);
            if get_record(after, checksum(chain, bad)).is_some() {
                return true;
            }
        }
    }
    if bytes.len() > 12 {
        for at in 4..bytes.len() - 8 {
            let (_, tail) = bytes.split_at(at);
            if let Some((sum, after)) = get_number(tail, 8) {
                if get_record(after, sum).is_some() {
                    return true;
                }
            }
        }
    }
    false
}

/// The history of a file, the checksum of its last record, and how many bytes are good. What comes
/// after those was cut short by a stop: it goes, and for good, before anything is added.
fn history(bytes: &[u8], owner: &Id) -> Result<(Voter, u64, usize), Lost> {
    if bytes.len() < 48 {
        return Err(Lost::Unreadable);
    }
    let (head, mut rest) = bytes.split_at(48);
    let (expected, first) = header(owner);
    if !same_bytes(head, &expected) {
        let (_, whose) = head.split_at(8);
        let (whose, _) = whose.split_at(32);
        return Err(if same_bytes(whose, owner) { Lost::Unreadable } else { Lost::WrongOwner });
    }
    let mut chain = first;
    let mut voter = Voter::blank(0);
    let mut records: u64 = 0;
    while let Some((facts, sum, after)) = get_record(rest, chain) {
        if !recall_all(&mut voter, facts) {
            return Err(Lost::Unreadable);
        }
        chain = sum;
        rest = after;
        records = 1;
    }
    // The first record is written before the file gets its name, so it is always whole.
    if records == 0 || good_record_after(rest, chain) {
        return Err(Lost::Unreadable);
    }
    Ok((voter, chain, bytes.len() - rest.len()))
}

fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    *a == *b
}

/// The file of the journal. What its contracts say is assumed of the machine, and not proved.
pub trait Disk {

    /// The whole file.
    fn read(&mut self) -> Option<Vec<u8>>;

    /// Cuts the file to its first `len` bytes. These four say yes once the disk holds the result.
    fn keep(&mut self, len: usize) -> bool;

    fn add(&mut self, bytes: &[u8]) -> bool;

    /// Puts a new file in the place of the old one, or of none, at once.
    fn replace(&mut self, bytes: &[u8]) -> bool;

    fn size(&self) -> u64;
}

/// The voter and its journal. Votes come out of `commit` alone, once the disk holds them.
#[derive(Clone)]
pub struct Keeper<D> {
    voter: Voter,
    pub disk: D,
    owner: Id,
    chain: u64,
    waiting: Vec<Vote>,
    /// The disk refused something, so nobody knows what it holds.
    broken: bool,
}

impl<D: Disk> Keeper<D> {
    /// The very first start.
    pub fn create(disk: D, owner: Id, genesis: Block) -> Keeper<D> {
        Keeper::begin(disk, owner, Voter::start(genesis))
    }

    /// After the record was lost. `from` has to be later than every slot that this validator ever
    /// sent a vote in: the proof rests on it, and no program can check it.
    pub fn resume(disk: D, owner: Id, from: Slot) -> Keeper<D> {
        Keeper::begin(disk, owner, Voter::blank(from))
    }

    /// Every later start. On `Lost`, stay silent: there is no safe default.
    pub fn open(mut disk: D, owner: Id) -> Result<Keeper<D>, Lost> {
        let Some(bytes) = disk.read() else { return Err(Lost::Disk) };
        let (voter, chain, good) = history(&bytes, &owner)?;
        // Also when there is nothing to cut: what was read may be in the machine's memory only, if
        // the program died before its sync.
        if !disk.keep(good) {
            return Err(Lost::Disk);
        }
        Ok(Keeper { voter, disk, owner, chain, waiting: Vec::new(), broken: false })
    }

    /// Writes a file with all that `voter` knows.
    fn begin(disk: D, owner: Id, voter: Voter) -> Keeper<D> {
        let mut keeper = Keeper { voter, disk, owner, chain: 0, waiting: Vec::new(), broken: false };
        if !keeper.write_anew() {
            keeper.broken = true;
        }
        keeper
    }

    pub fn root(&self) -> Slot {
        self.voter.root()
    }

    /// All that it remembers, for a program around it that keeps its own copy.
    pub fn facts(&self) -> Vec<Fact> {
        self.voter.all_facts()
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// Decides. Nothing may be sent yet.
    pub fn handle(&mut self, event: Event) {
        if self.broken {
            return;
        }
        let mut out = Vec::new();
        self.voter.handle(event, &mut out);
        self.waiting.append(&mut out);
    }

    /// Makes the disk hold the votes since the last commit, and returns them to be sent. One sync
    /// serves them all. After None the validator stays silent until it is opened again.
    pub fn commit(&mut self) -> Option<Vec<Vote>> {
        if self.broken {
            return None;
        }
        if self.waiting.len() > 0 {
            let saved = if self.disk.size() > COMPACT_AT { self.write_anew() } else { self.write_more() };
            if !saved {
                self.broken = true;
                self.waiting = Vec::new();
                return None;
            }
        }
        Some(mem::take(&mut self.waiting))
    }

    /// Adds a record of what is new.
    fn write_more(&mut self) -> bool {
        let facts = self.voter.take_facts();
        if facts.len() == 0 {
            return true;
        }
        let Some((bytes, sum)) = new_record(self.chain, &facts) else { return false };
        self.chain = sum;
        self.disk.add(&bytes)
    }

    /// Writes the whole file anew, in one record.
    fn write_anew(&mut self) -> bool {
        let (mut bytes, first) = header(&self.owner);
        let facts = self.voter.all_facts();
        let _ = self.voter.take_facts();
        let Some((mut record, sum)) = new_record(first, &facts) else { return false };
        bytes.append(&mut record);
        self.chain = sum;
        self.disk.replace(&bytes)
    }
}

/// All that goes out for these events, from the genesis block on: the contracts above, put together.
pub fn play<D: Disk>(disk: D, owner: Id, genesis: Block, events: Vec<Event>) -> Vec<Vote> {
    let mut keeper = Keeper::create(disk, owner, genesis);
    let mut votes = Vec::new();
    if keeper.is_broken() {
        return votes;
    }
    for event in events {
        keeper.handle(event);
        let Some(mut sent) = keeper.commit() else { return votes };
        votes.append(&mut sent);
    }
    votes
}
