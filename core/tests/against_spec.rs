//! The program against a transcription of the specification, on random events.

mod common;
use common::*;
use votor_core::voter::*;

#[test]
fn same_votes_as_the_specification() {
    let runs: u64 = std::env::var("RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(100_000);
    let (mut events, mut votes, mut kinds) = (0u64, 0u64, [0u64; 5]);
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
            // The order of votes sent again is free.
            if matches!(e, Event::Standstill(_)) {
                assert_eq!(sorted(got.clone()), sorted(want), "seed {seed}, {e:?}");
            } else {
                assert_eq!(got, want, "seed {seed}, {e:?}");
            }
            assert_eq!(voter.root(), model.now.root);
            for v in &got {
                kinds[match v {
                    Vote::Notarize(_) => 0,
                    Vote::Skip(_) => 1,
                    Vote::Finalize(_) => 2,
                    Vote::NotarFallback(_) => 3,
                    Vote::SkipFallback(_) => 4,
                }] += 1;
            }
            sent.extend(got);
        }
        assert_eq!(clash(&sent), None, "seed {seed}");
    }
    assert!(kinds.iter().all(|&n| n > runs / 10), "a kind of vote was hardly tried: {kinds:?}");
    println!("{runs} runs, {events} events, {votes} votes {kinds:?}");
}

#[test]
fn far_slots_are_ignored() {
    let mut voter = Voter::start(GENESIS);
    let mut out = Vec::new();
    for slot in [REACH, REACH + 1, u64::MAX - 1, u64::MAX] {
        voter.handle(Event::Timeout(slot), &mut out);
        voter.handle(Event::SafeToSkip(slot), &mut out);
        voter.handle(Event::Notarized(block(slot, 1)), &mut out);
        voter.handle(Event::Standstill(slot), &mut out);
    }
    assert!(out.is_empty());
    voter.handle(Event::Rooted(u64::MAX - 1), &mut out);
    voter.handle(Event::Timeout(u64::MAX), &mut out);
    voter.handle(Event::SafeToSkip(u64::MAX), &mut out);
    assert_eq!(voter.root(), u64::MAX - 1);
    assert_eq!(clash(&out), None);
}
