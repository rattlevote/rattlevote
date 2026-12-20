//! Crashes, power cuts and damaged files, with the real journal.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;
use votor_core::{Guarded, Lost};
use votor_core::voter::*;

const ME: Id = [7; 32];

fn fresh(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("votor-core-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.join("votes.bin")
}

/// The power fails at any moment, also within a write: the file keeps all that was synced, and any
/// number of the bytes added since. The validator goes on from that, and never contradicts itself.
#[test]
fn power_cuts_at_any_byte() {
    let path = fresh("cuts");
    let runs: u64 = std::env::var("CUTS").ok().and_then(|s| s.parse().ok()).unwrap_or(150);
    let (mut cuts, mut torn, mut votes) = (0, 0, 0);
    for seed in 0..runs {
        let _ = fs::remove_file(&path);
        let mut rng = Rng(1_000_000 + seed);
        let mut node = Guarded::create(&path, ME, GENESIS).unwrap();
        let mut sent = Vec::new();
        for _ in 0..40 {
            let before = fs::read(&path).unwrap();
            node.handle(event(&mut rng, node.root()));
            let out = node.commit().unwrap();
            if rng.below(8) == 0 {
                // It failed before the sync returned: `out` was never sent.
                cuts += 1;
                let after = fs::read(&path).unwrap();
                assert_eq!(after[..before.len()], before[..]);
                let extra = rng.below((after.len() - before.len()) as u64 + 1) as usize;
                torn += (extra > 0 && before.len() + extra < after.len()) as u64;
                drop(node);
                fs::write(&path, &after[..before.len() + extra]).unwrap();
                node = Guarded::open(&path, ME).unwrap();
            } else {
                votes += out.len();
                sent.extend(out);
                if rng.below(10) == 0 {
                    drop(node);
                    node = Guarded::open(&path, ME).unwrap();
                }
            }
        }
        assert_eq!(clash(&sent), None, "seed {seed}");
    }
    assert!(torn > 10);
    println!("{runs} runs, {cuts} power cuts ({torn} within a record), {votes} votes sent");
}

/// After a plain restart, the votes are those of the specification, whose restart reads the disk. With
/// one difference: the specification writes the disk when a vote is cast, and the journal also when old
/// votes are sent again and something new was learned. So it can know more after a restart, never less.
#[test]
fn restarts_as_the_specification_says() {
    let path = fresh("restarts");
    for seed in 0..150 {
        let _ = fs::remove_file(&path);
        let mut rng = Rng(2_000_000 + seed);
        let mut node = Guarded::create(&path, ME, GENESIS).unwrap();
        let mut model = Model::start(GENESIS);
        for _ in 0..40 {
            let e = event(&mut rng, model.now.root);
            let want = model.step(e);
            if !want.is_empty() {
                model.disk = model.now.clone();
            }
            node.handle(e);
            assert_eq!(sorted(node.commit().unwrap()), sorted(want), "seed {seed}, {e:?}");
            if rng.below(8) == 0 {
                model.restart();
                drop(node);
                node = Guarded::open(&path, ME).unwrap();
            }
        }
    }
}

#[test]
fn without_its_record_it_stays_silent() {
    let path = fresh("lost");
    assert!(matches!(Guarded::open(&path, ME), Err(Lost::Io(_))));
    drop(Guarded::create(&path, ME, GENESIS).unwrap());
    // A second first start would forget every vote.
    assert!(Guarded::create(&path, ME, GENESIS).is_err());
    assert!(matches!(Guarded::open(&path, [8; 32]), Err(Lost::WrongOwner)));
    let good = fs::read(&path).unwrap();
    // Any bit of the header or of the first record.
    for at in 0..good.len() {
        for bit in 0..8 {
            let mut bad = good.clone();
            bad[at] ^= 1 << bit;
            fs::write(&path, &bad).unwrap();
            assert!(Guarded::open(&path, ME).is_err(), "byte {at}, bit {bit}");
        }
    }
    for len in 0..good.len() {
        fs::write(&path, &good[..len]).unwrap();
        assert!(Guarded::open(&path, ME).is_err(), "length {len}");
    }
}

/// The disk spoils any one byte of a file with many records. Only the last record may go unnoticed.
#[test]
fn damage_to_old_records_is_noticed() {
    let path = fresh("damage");
    let mut node = Guarded::create(&path, ME, GENESIS).unwrap();
    let mut ends = vec![fs::metadata(&path).unwrap().len() as usize];
    let mut rng = Rng(3);
    for _ in 0..400 {
        node.handle(event(&mut rng, node.root()));
        node.commit().unwrap();
        let end = fs::metadata(&path).unwrap().len() as usize;
        if end > ends[ends.len() - 1] {
            ends.push(end);
        }
    }
    drop(node);
    assert!(ends.len() > 10);
    let good = fs::read(&path).unwrap();
    let last = ends[ends.len() - 2];
    for at in 0..good.len() {
        for flip in [1, 0x80, 0xff] {
            let mut bad = good.clone();
            bad[at] ^= flip;
            fs::write(&path, &bad).unwrap();
            assert_eq!(Guarded::open(&path, ME).is_ok(), at >= last, "byte {at}");
        }
    }
}

#[test]
fn the_file_stays_small() {
    let path = fresh("small");
    let mut node = Guarded::create(&path, ME, GENESIS).unwrap();
    let mut most = 0;
    let mut sent = Vec::new();
    // Skips alone, with many slots to a commit, so that there are few syncs.
    for round in 0..40u64 {
        let base = node.root();
        for k in 1..=4_000 {
            node.handle(Event::Timeout(base + k));
        }
        sent.extend(node.commit().unwrap());
        node.handle(Event::Rooted(base + 3_990));
        most = most.max(node.journal_size());
        if round % 10 == 0 {
            drop(node);
            node = Guarded::open(&path, ME).unwrap();
            node.handle(Event::Rooted(base + 3_990));
        }
    }
    assert!(most < 2 << 20, "{most}");
    let mut slots: Vec<_> = sent.iter().map(Vote::slot).collect();
    slots.sort();
    slots.dedup();
    assert_eq!(slots.len(), sent.len());
}
