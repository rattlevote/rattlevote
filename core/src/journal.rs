//! The record on disk: a file to which a few bytes are added, and never changed.
//!
//! A record holds the facts of one commit: its length, its facts, and a checksum over both and over
//! all the records before it. One that the power cut short fails its checksum, so a record counts
//! whole or not at all. Its votes had not been sent, since they wait for the sync.
//!
//! One thing it can't tell: a last record that the disk spoiled after a good sync looks the same as
//! one that a power cut spoiled before it. The proof assumes that a synced record stays readable.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::voter::{Block, Fact, Id, Vote, Voter};

const MAGIC: &[u8; 8] = b"VOTOR-J1";
const HEADER: usize = 8 + 32 + 8;
/// Past this size the file is written anew, with what is still of use.
const COMPACT_AT: u64 = 1 << 20;

/// Why there is no history to vote from. The caller has to stay silent.
#[derive(Debug)]
pub enum Lost {
    Io(io::Error),
    /// The file is not a journal, or its first record is damaged.
    Unreadable,
    /// It is the journal of another validator.
    WrongOwner,
}

impl From<io::Error> for Lost {
    fn from(e: io::Error) -> Lost {
        Lost::Io(e)
    }
}

pub struct Journal {
    path: PathBuf,
    file: File,
    owner: Id,
    chain: u64,
    size: u64,
}

/// FNV-1a. It finds accidents, and not an attacker, who could write the file anyway.
fn checksum(seed: u64, bytes: &[u8]) -> u64 {
    let mut h = seed ^ 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn put_block(out: &mut Vec<u8>, b: &Block) {
    out.extend_from_slice(&b.slot.to_le_bytes());
    out.extend_from_slice(&b.id);
}

fn put_fact(out: &mut Vec<u8>, fact: &Fact) {
    let mut tagged_slot = |tag: u8, slot: u64| {
        out.push(tag);
        out.extend_from_slice(&slot.to_le_bytes());
    };
    match fact {
        Fact::Voted(Vote::Skip(k)) => tagged_slot(1, *k),
        Fact::Voted(Vote::Finalize(k)) => tagged_slot(2, *k),
        Fact::Voted(Vote::SkipFallback(k)) => tagged_slot(3, *k),
        Fact::Rooted(k) => tagged_slot(4, *k),
        Fact::Voted(Vote::Notarize(b)) => {
            out.push(5);
            put_block(out, b);
        }
        Fact::Voted(Vote::NotarFallback(b)) => {
            out.push(6);
            put_block(out, b);
        }
        Fact::Certified(b) => {
            out.push(7);
            put_block(out, b);
        }
        Fact::Ready(k, b) => {
            tagged_slot(8, *k);
            put_block(out, b);
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.bytes.len() {
            return None;
        }
        let (a, b) = self.bytes.split_at(n);
        self.bytes = b;
        Some(a)
    }

    fn number(&mut self) -> Option<u64> {
        let mut word = [0u8; 8];
        word.copy_from_slice(self.take(8)?);
        Some(u64::from_le_bytes(word))
    }

    fn block(&mut self) -> Option<Block> {
        let slot = self.number()?;
        let mut id = [0u8; 32];
        id.copy_from_slice(self.take(32)?);
        Some(Block { slot, id })
    }

    fn fact(&mut self) -> Option<Fact> {
        let tag = self.take(1)?[0];
        Some(match tag {
            1 => Fact::Voted(Vote::Skip(self.number()?)),
            2 => Fact::Voted(Vote::Finalize(self.number()?)),
            3 => Fact::Voted(Vote::SkipFallback(self.number()?)),
            4 => Fact::Rooted(self.number()?),
            5 => Fact::Voted(Vote::Notarize(self.block()?)),
            6 => Fact::Voted(Vote::NotarFallback(self.block()?)),
            7 => Fact::Certified(self.block()?),
            8 => {
                let slot = self.number()?;
                Fact::Ready(slot, self.block()?)
            }
            _ => return None,
        })
    }
}

fn record(chain: u64, facts: &[Fact]) -> (Vec<u8>, u64) {
    let mut out = vec![0u8; 4];
    for fact in facts {
        put_fact(&mut out, fact);
    }
    let len = (out.len() - 4) as u32;
    out[..4].copy_from_slice(&len.to_le_bytes());
    let sum = checksum(chain, &out);
    out.extend_from_slice(&sum.to_le_bytes());
    (out, sum)
}

fn sync_folder(path: &Path) -> io::Result<()> {
    let folder = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    File::open(folder)?.sync_all()
}

/// Writes a whole new journal beside `path`, makes the disk hold it, and puts it in place.
fn write_new(path: &Path, owner: Id, voter: &Voter) -> io::Result<Journal> {
    let mut bytes = Vec::with_capacity(HEADER);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&owner);
    let head = checksum(0, &bytes);
    bytes.extend_from_slice(&head.to_le_bytes());
    let (first, chain) = record(head, &voter.all_facts());
    bytes.extend_from_slice(&first);

    let mut name = path.as_os_str().to_os_string();
    name.push(".new");
    let beside = PathBuf::from(name);
    let mut file = File::create(&beside)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    fs::rename(&beside, path)?;
    sync_folder(path)?;
    Ok(Journal { path: path.to_path_buf(), file, owner, chain, size: bytes.len() as u64 })
}

impl Journal {
    /// The first start of a validator, or a start that its operator vouches for. It never replaces
    /// a file that is there.
    pub fn create(path: &Path, owner: Id, voter: &Voter) -> io::Result<Journal> {
        if fs::exists(path)? {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        write_new(path, owner, voter)
    }

    /// Reads the history back.
    pub fn open(path: &Path, owner: Id) -> Result<(Journal, Voter), Lost> {
        let mut file = OpenOptions::new().read(true).append(true).open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        if bytes.len() < HEADER || &bytes[..8] != MAGIC {
            return Err(Lost::Unreadable);
        }
        let mut chain = checksum(0, &bytes[..40]);
        if bytes[40..48] != chain.to_le_bytes() {
            return Err(Lost::Unreadable);
        }
        if bytes[8..40] != owner {
            return Err(Lost::WrongOwner);
        }
        let mut voter = Voter::blank(0);
        let mut at = HEADER;
        while let Some((facts, sum, end)) = read_record(&bytes, at, chain) {
            for fact in facts {
                if !voter.recall(fact) {
                    return Err(Lost::Unreadable);
                }
            }
            chain = sum;
            at = end;
        }
        // The first record is written before the file gets its name, so it is always whole.
        if at == HEADER {
            return Err(Lost::Unreadable);
        }
        if at < bytes.len() {
            // A power cut can only spoil the last record, since the one before had its sync. With a
            // good record after the bad one, the disk lost votes that may have been sent.
            if good_record_after(&bytes, at, chain) {
                return Err(Lost::Unreadable);
            }
            // What the power cut short. It goes, and for good, before anything is added.
            file.set_len(at as u64)?;
        }
        // What was read may be in the machine's memory only, if the program died before its sync.
        file.sync_all()?;
        let journal =
            Journal { path: path.to_path_buf(), file, owner, chain, size: at as u64 };
        Ok((journal, voter))
    }

    /// Adds one record. The disk may not hold it until `sync`.
    pub fn append(&mut self, facts: &[Fact]) -> io::Result<()> {
        let (bytes, sum) = record(self.chain, facts);
        self.file.write_all(&bytes)?;
        self.chain = sum;
        self.size += bytes.len() as u64;
        Ok(())
    }

    /// Returns once the disk holds all that was added.
    pub fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn is_large(&self) -> bool {
        self.size > COMPACT_AT
    }

    /// Writes the file anew. `voter` must hold nothing that was not added.
    pub fn compact(&mut self, voter: &Voter) -> io::Result<()> {
        *self = write_new(&self.path.clone(), self.owner, voter)?;
        Ok(())
    }
}

/// Every record ends with its checksum, which is all that is needed to check the next one.
fn good_record_after(bytes: &[u8], bad: usize, chain: u64) -> bool {
    // If it is the checksum itself that is bad, the next record was made with the right one.
    let mut head = Reader { bytes: &bytes[bad..] };
    if let Some(len) = head.take(4) {
        let end = 4 + u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
        if bytes.len() - bad > end + 8 {
            let sum = checksum(chain, &bytes[bad..bad + end]);
            if read_record(bytes, bad + end + 8, sum).is_some() {
                return true;
            }
        }
    }
    (bad + 12..bytes.len()).any(|at| {
        let mut sum = [0u8; 8];
        sum.copy_from_slice(&bytes[at - 8..at]);
        read_record(bytes, at, u64::from_le_bytes(sum)).is_some()
    })
}

fn read_record(bytes: &[u8], at: usize, chain: u64) -> Option<(Vec<Fact>, u64, usize)> {
    let mut head = Reader { bytes: &bytes[at..] };
    let len = head.take(4)?;
    let len = u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
    let body = head.take(len)?;
    let sum = head.number()?;
    if checksum(chain, &bytes[at..at + 4 + len]) != sum {
        return None;
    }
    let mut body = Reader { bytes: body };
    let mut facts = Vec::new();
    while !body.bytes.is_empty() {
        facts.push(body.fact()?);
    }
    Some((facts, sum, at + 4 + len + 8))
}
