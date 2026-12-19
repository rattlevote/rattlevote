//! Random histories against the specification, and power cuts on a real file. It is a program and not
//! a test, so that Rattle can build it too: `bazel run //tests/common:check -- 20000 100` in this folder.

#[path = "mod.rs"]
mod common;
use common::*;
use std::fs;
use votor_core::Guarded;
use votor_core::voter::*;

const ME: Id = [7; 32];

fn histories(runs: u64) {
    let (mut events, mut votes) = (0u64, 0u64);
    for seed in 0..runs {
        let mut rng = Rng(seed);
        let (mut model, mut voter) = (Model::start(GENESIS), Voter::start(GENESIS));
        let mut sent = Vec::new();
        for _ in 0..60 {
            let e = event(&mut rng, model.now.root);
            let want = model.step(e);
            let mut got = Vec::new();
            voter.handle(e, &mut got);
            events += 1;
            votes += got.len() as u64;
            if matches!(e, Event::Standstill(_)) {
                assert!(sorted(got.clone()) == sorted(want), "seed {seed}");
            } else {
                assert!(got == want, "seed {seed}");
            }
            sent.extend(got);
        }
        assert!(clash(&sent).is_none(), "seed {seed}");
    }
    println!("{runs} histories, {events} events, {votes} votes, 0 differences");
}

fn power_cuts(runs: u64) {
    let path = std::env::temp_dir().join("votor-check.bin");
    let (mut cuts, mut torn, mut votes) = (0u64, 0u64, 0u64);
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
                cuts += 1;
                let after = fs::read(&path).unwrap();
                let extra = rng.below((after.len() - before.len()) as u64 + 1) as usize;
                if extra > 0 && before.len() + extra < after.len() {
                    torn += 1;
                }
                drop(node);
                fs::write(&path, &after[..before.len() + extra]).unwrap();
                node = Guarded::open(&path, ME).unwrap();
            } else {
                votes += out.len() as u64;
                sent.extend(out);
            }
        }
        assert!(clash(&sent).is_none(), "seed {seed}");
    }
    let _ = fs::remove_file(&path);
    println!("{runs} runs, {cuts} power cuts ({torn} within a record), {votes} votes sent, 0 contradictions");
}

fn main() {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<u64>().unwrap());
    histories(args.next().unwrap_or(20_000));
    power_cuts(args.next().unwrap_or(100));
}
