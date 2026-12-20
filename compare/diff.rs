//! Runs Votor's core beside the event handler of agave-votor 4.5.1, event by event, and compares
//! the votes. It is a child of the crate's own `event_handler::tests`, whose test context it uses.
//! See compare/README.md.

use super::*;
use std::io::Write;
use std::time::Duration as Span;
use votor_core::disk::FileDisk;
use votor_core::keeper::{Disk, Keeper};
use votor_core::voter as my;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

fn mine(b: Block) -> my::Block {
    my::Block { slot: b.slot, id: *b.block_id.as_bytes() }
}

fn vote(v: &Vote) -> my::Vote {
    match v {
        Vote::Notarize(v) => my::Vote::Notarize(mine(v.block)),
        Vote::Finalize(v) => my::Vote::Finalize(v.slot),
        Vote::Skip(v) => my::Vote::Skip(v.slot),
        Vote::NotarizeFallback(v) => my::Vote::NotarFallback(mine(v.block)),
        Vote::SkipFallback(v) => my::Vote::SkipFallback(v.slot),
        Vote::Genesis(_) => panic!("a genesis vote"),
    }
}

fn sorted(mut v: Vec<my::Vote>) -> Vec<my::Vote> {
    v.sort_by_key(|x| format!("{:020} {x:?}", x.slot()));
    v
}

const SLOTS: u64 = 14;
type Banks = Vec<Vec<Arc<Bank>>>;

/// Three blocks a slot: 0 goes on from 0, 1 goes on from either, 2 leaves a slot out.
fn banks(ctx: &EventHandlerTestContext, in_forks: bool) -> Banks {
    let genesis = ctx.bank_forks.read().unwrap().root_bank();
    let mut all: Banks = vec![vec![genesis; 3]];
    for slot in 1..=SLOTS {
        let mut row = Vec::new();
        for n in 0..3usize {
            let back = if n == 2 && slot >= 2 { 2 } else { 1 };
            let from = if n == 1 { (slot % 2) as usize } else { 0 };
            let parent = all[(slot - back) as usize][from].clone();
            let bank = Bank::new_from_parent(parent, SlotLeader::new_unique(), slot);
            bank.set_block_id(Some(BlockId::new_unique()));
            bank.freeze();
            if in_forks && n == 0 {
                ctx.bank_forks.write().unwrap().insert(bank);
                row.push(ctx.bank_forks.read().unwrap().get(slot).unwrap());
            } else {
                row.push(Arc::new(bank));
            }
        }
        all.push(row);
    }
    all
}

fn id(b: &Bank) -> Block {
    Block { slot: b.slot(), block_id: b.block_id().unwrap_or_default() }
}

struct Counts {
    events: u64,
    votes: u64,
    roots: u64,
    parents: u64,
    restarts: u64,
}

fn forget(ctx: &mut EventHandlerTestContext) {
    ctx.local_context.pending_blocks.clear();
    ctx.local_context.finalized_blocks.clear();
    ctx.local_context.received_shred.clear();
    ctx.local_context.standstill_slot = None;
}

fn run(ctx: &mut EventHandlerTestContext, all: &Banks, seed: u64, steps: u64, rooting: bool, n: &mut Counts) {
    let mut rng = Rng(seed);
    let me = ctx.local_context.my_pubkey;
    let _ = remove_file(ctx.vote_history_storage.filename(&me));
    ctx.voting_context.vote_history = VoteHistory::new(me, 0);
    ctx.voting_context.vote_history.initialize_genesis(Block::default());
    forget(ctx);
    let start = my::Voter::start(mine(Block::default()));
    let mut ours = start.clone();
    // What our journal would hold: the history as it was at the last vote.
    let mut disk = start;

    for step in 0..steps {
        let root = |ctx: &EventHandlerTestContext| {
            ctx.bank_forks.read().unwrap().root().max(ctx.voting_context.vote_history.root())
        };
        let old_root = root(ctx);
        let slot = (old_root + rng.below(8)).min(SLOTS);
        let bank = all[slot as usize][[0, 0, 0, 1, 1, 2][rng.below(6) as usize]].clone();
        let b = id(&bank);
        let parent = id(&all[slot.saturating_sub(1) as usize][(rng.below(4) == 0) as usize]);
        let (theirs, event) = match rng.below(if rooting { 28 } else { 24 }) {
            0..8 => {
                let parent = Block {
                    slot: bank.parent_slot(),
                    block_id: bank.parent_block_id().unwrap_or_default(),
                };
                (
                    VotorEvent::Block(CompletedBlock { slot, bank: bank.clone() }),
                    Some(my::Event::Replayed { block: mine(b), parent: mine(parent) }),
                )
            }
            8..12 => (VotorEvent::BlockNotarized(b), Some(my::Event::Notarized(mine(b)))),
            12..17 => (
                VotorEvent::ParentReady { slot, parent_block: parent },
                Some(my::Event::ParentReady { slot, parent: mine(parent) }),
            ),
            17 => (VotorEvent::Timeout(slot), Some(my::Event::Timeout(slot))),
            18 => (VotorEvent::TimeoutCrashedLeader(slot), Some(my::Event::LeaderTimeout(slot))),
            19 => (VotorEvent::FirstShred(slot), Some(my::Event::FirstShred(slot))),
            20 => (VotorEvent::SafeToNotar(b), Some(my::Event::SafeToNotar(mine(b)))),
            21 => (VotorEvent::SafeToSkip(slot), Some(my::Event::SafeToSkip(slot))),
            22 => (VotorEvent::Standstill(slot), Some(my::Event::Standstill(slot))),
            23 => {
                // A restart from the file that Agave wrote; ours from what the journal would hold.
                n.restarts += 1;
                let store = ctx.vote_history_storage.clone();
                ctx.voting_context.vote_history = VoteHistory::restore(store.as_ref(), &me)
                    .unwrap_or_else(|_| VoteHistory::new(me, 0));
                ctx.voting_context.vote_history.initialize_genesis(Block::default());
                forget(ctx);
                ours = my::Voter::blank(0);
                for fact in disk.all_facts() {
                    assert!(ours.recall(fact));
                }
                // The root of the banks outlives this restart.
                ours.handle(my::Event::Rooted(old_root), &mut Vec::new());
                continue;
            }
            _ => (VotorEvent::Finalized(b, false), None),
        };
        if theirs.should_ignore(old_root) {
            // Agave's loop drops it before its handler; ours has to give no vote for it.
            let mut got = Vec::new();
            if let Some(e) = event {
                ours.handle(e, &mut got);
            }
            assert!(got.is_empty(), "seed {seed}, step {step}: {event:?} gave {got:?}");
            continue;
        }
        let again = matches!(theirs, VotorEvent::Standstill(_));
        if again {
            ctx.local_context.standstill_slot = None;
        }
        let asked = matches!(theirs, VotorEvent::ParentReady { .. });
        let ready = ctx.voting_context.vote_history.highest_parent_ready();
        let ops = EventHandler::handle_event(
            theirs,
            &ctx.timer_manager,
            &ctx.shared_context,
            &mut ctx.voting_context,
            &ctx.root_context,
            &mut ctx.local_context,
        )
        .unwrap();
        // Nobody reads these channels here, and some would fill up.
        while ctx.repair_event_receiver.try_recv().is_ok() {}
        while ctx.own_vote_receiver.try_recv().is_ok() {}
        while ctx.commitment_receiver.try_recv().is_ok() {}
        while ctx.consensus_metrics_receiver.try_recv().is_ok() {}
        while ctx.own_reward_aggregates_receiver.try_recv().is_ok() {}
        while ctx.drop_bank_receiver.try_recv().is_ok() {}
        let mut want = Vec::new();
        for op in ops {
            match op {
                BLSOp::PushVote { vote: v } => want.push(vote(&v.vote)),
                BLSOp::RefreshVotes { votes } => want.extend(votes.iter().map(|v| vote(&v.vote))),
                _ => panic!("certificates from the event handler"),
            }
        }

        // The specification takes the new root, and a parent that Agave finds ready by itself, as
        // events from outside. Agave does them in this order.
        let mut got = Vec::new();
        if let Some(e) = event {
            ours.handle(e, &mut got);
        }
        let new_root = root(ctx);
        if new_root != old_root {
            n.roots += 1;
            ours.handle(my::Event::Rooted(new_root), &mut got);
        }
        let now = ctx.voting_context.vote_history.highest_parent_ready();
        if !asked && now != ready && let Some((slot, parent)) = now && ready.is_none_or(|r| r.0 < slot) {
            n.parents += 1;
            ours.handle(my::Event::ParentReady { slot, parent: mine(parent) }, &mut got);
        }
        n.events += 1;
        n.votes += want.len() as u64;
        if again {
            (got, want) = (sorted(got), sorted(want));
        } else if !got.is_empty() {
            disk = ours.clone();
        }
        assert_eq!(got, want, "seed {seed}, step {step}: {event:?}");
    }
}

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(default)
}

#[test]
fn same_votes_as_agave() {
    let (from, runs) = (number("FROM", 0), number("RUNS", 1_000));
    let mut ctx = setup();
    let all = banks(&ctx, false);
    let mut n = Counts { events: 0, votes: 0, roots: 0, parents: 0, restarts: 0 };
    for seed in from..from + runs {
        run(&mut ctx, &all, seed, 50, false, &mut n);
    }
    println!("{runs} runs from {from}: {} events, {} votes, {} restarts, 0 differences", n.events, n.votes, n.restarts);
}

#[test]
fn same_votes_as_agave_with_roots() {
    let (from, runs) = (number("FROM", 0), number("ROOT_RUNS", 20));
    let mut n = Counts { events: 0, votes: 0, roots: 0, parents: 0, restarts: 0 };
    for seed in from..from + runs {
        let mut ctx = setup();
        let all = banks(&ctx, true);
        run(&mut ctx, &all, seed ^ 0xabcd_0000, 60, true, &mut n);
    }
    println!(
        "{runs} runs with roots from {from}: {} events, {} votes, {} roots, {} parents found ready, {} restarts, 0 differences",
        n.events, n.votes, n.roots, n.parents, n.restarts
    );
}

// Speed ---------------------------------------------------------------------------------------

fn median(mut t: Vec<Span>) -> f64 {
    t.sort();
    t[t.len() / 2].as_secs_f64() * 1e6
}

/// Our file, with or without the sync.
struct MaySync {
    disk: FileDisk,
    plain: std::fs::File,
    sync: bool,
}

impl Disk for MaySync {
    fn read(&mut self) -> Option<Vec<u8>> {
        self.disk.read()
    }
    fn keep(&mut self, len: usize) -> bool {
        self.disk.keep(len)
    }
    fn add(&mut self, bytes: &[u8]) -> bool {
        if self.sync { self.disk.add(bytes) } else { self.plain.write_all(bytes).is_ok() }
    }
    fn replace(&mut self, bytes: &[u8]) -> bool {
        self.disk.replace(bytes)
    }
    fn size(&self) -> u64 {
        self.disk.size()
    }
}

/// What it takes to save one more vote, with this many slots not final yet.
#[test]
#[ignore]
fn cost_of_saving_a_vote() {
    let dir = TempDir::new().unwrap();
    println!("| slots not final | Agave, no sync | Agave, if it did sync | ours, no sync | ours, with sync | Agave bytes | our bytes |");
    for slots in [4u64, 32, 256, 2_000] {
        let key = Keypair::new();
        let store = FileVoteHistoryStorage::new(dir.path().to_path_buf());
        let mut agave = VoteHistory::new(key.pubkey(), 0);
        let path = dir.path().join(format!("ours-{slots}"));
        let disk = MaySync {
            disk: FileDisk::new(&path),
            plain: std::fs::File::create(dir.path().join(format!("plain-{slots}"))).unwrap(),
            sync: true,
        };
        let mut ours = Keeper::create(disk, [1; 32], mine(Block::default()));
        let block = |slot| Block { slot, block_id: BlockId::new_unique() };
        let mut fill = |b: Block, agave: &mut VoteHistory, ours: &mut Keeper<MaySync>| {
            if b.slot == 1 || b.slot % 4 == 0 {
                let p = Block { slot: b.slot - 1, block_id: BlockId::default() };
                agave.add_parent_ready(b.slot, p);
                ours.handle(my::Event::ParentReady { slot: b.slot, parent: mine(p) });
            }
            agave.add_vote(Vote::new_skip_vote(b.slot));
            ours.handle(my::Event::Timeout(b.slot));
        };
        for slot in 1..=slots {
            fill(block(slot), &mut agave, &mut ours);
        }
        // The rest of the last window, so that a round is one vote.
        ours.handle(my::Event::SafeToNotar(mine(block(slots))));
        ours.commit().unwrap();
        let rounds = 60;
        let size = ours.disk.size();
        let mut theirs = 0;
        let mut t = [vec![], vec![], vec![], vec![]];
        // One way after the other, or the sync of one slows the next. Agave's history is the same
        // in each round, with one vote more.
        for (at, sync) in [(0, false), (1, true)] {
            for _ in 0..rounds {
                let mut agave = agave.clone();
                agave.add_vote(Vote::new_notarization_vote(block(slots + 1)));
                let now = Instant::now();
                let saved = SavedVoteHistory::new(&agave, &key).unwrap();
                store.store(&SavedVoteHistoryVersions::from(saved)).unwrap();
                if sync {
                    std::fs::File::open(store.filename(&key.pubkey())).unwrap().sync_all().unwrap();
                }
                t[at].push(now.elapsed());
            }
            theirs = std::fs::metadata(store.filename(&key.pubkey())).unwrap().len();
        }
        // Ours with the decision. Each round is one vote more, and one fact in the journal.
        for (at, sync) in [(2, false), (3, true)] {
            ours.disk.sync = sync;
            for _ in 0..rounds {
                let event = my::Event::SafeToNotar(mine(block(slots)));
                let now = Instant::now();
                ours.handle(event);
                let votes = ours.commit().unwrap();
                t[at].push(now.elapsed());
                assert_eq!(votes.len(), 1);
            }
        }
        let each = (ours.disk.size() - size) / rounds;
        let [a, b, c, d] = t.map(median);
        println!("| {slots} | {a:.1} us | {b:.1} us | {c:.1} us | {d:.1} us | {theirs} | {each} |");
    }
}

/// The bookkeeping of slots that go well, with the root 32 slots behind. Ours decides too.
#[test]
#[ignore]
fn cost_of_deciding() {
    const N: u64 = 200_000;
    let ids: Vec<BlockId> = (0..=N).map(|i| solana_sha256_hasher_free(i).into()).collect();
    let at = |slot: u64| Block { slot, block_id: if slot == 0 { BlockId::default() } else { ids[slot as usize] } };
    let (mut t1, mut t2) = (vec![], vec![]);
    for _ in 0..7 {
        let now = Instant::now();
        let mut h = VoteHistory::new(Pubkey::default(), 0);
        h.initialize_genesis(Block::default());
        let mut sent = 0u64;
        for slot in 1..=N {
            let (b, p) = (at(slot), at(slot - 1));
            let first = slot % 4 == 0 || slot == 1;
            if first {
                h.add_parent_ready(slot, p);
            }
            let fits = if first { h.is_parent_ready(slot, &p) } else { h.voted_notar(p.slot) == Some(p.block_id) };
            if !h.voted(slot) && fits {
                h.add_vote(Vote::new_notarization_vote(b));
                sent += 1;
            }
            h.add_block_notarized(b);
            if h.is_block_notarized(&b) && !h.its_over(slot) && !h.bad_window(slot) && h.voted_notar(slot) == Some(b.block_id) {
                h.add_vote(Vote::new_finalization_vote(slot));
                sent += 1;
            }
            if slot > 32 {
                h.set_root(slot - 32);
            }
        }
        t1.push(now.elapsed());
        assert_eq!(sent, 2 * N);
        let now = Instant::now();
        let mut v = my::Voter::start(mine(Block::default()));
        let (mut out, mut sent) = (Vec::new(), 0);
        for slot in 1..=N {
            let (b, p) = (mine(at(slot)), mine(at(slot - 1)));
            if slot % 4 == 0 || slot == 1 {
                v.handle(my::Event::ParentReady { slot, parent: p }, &mut out);
            }
            v.handle(my::Event::Replayed { block: b, parent: p }, &mut out);
            v.handle(my::Event::Notarized(b), &mut out);
            if slot > 32 {
                v.handle(my::Event::Rooted(slot - 32), &mut out);
            }
            sent += out.len() as u64;
            out.clear();
            std::hint::black_box(v.take_facts());
        }
        t2.push(now.elapsed());
        assert_eq!(sent, 2 * N);
    }
    println!("a slot: Agave's VoteHistory {:.3} us, ours {:.3} us", median(t1) / N as f64, median(t2) / N as f64);
}

fn solana_sha256_hasher_free(i: u64) -> Hash {
    // Any distinct ids will do.
    let mut id = [0x5a; 32];
    id[..8].copy_from_slice(&(i.wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_le_bytes());
    Hash::new_from_array(id)
}
