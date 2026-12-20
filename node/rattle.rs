//! Rattlevote as the one that decides in this validator: which votes to cast, and when they may leave.
//! Agave keeps the network, the signatures, the clocks and the roots. Its own `VoteHistory` follows
//! what Rattlevote cast: its asserts are a second judge, and nothing is decided or saved with it.
//!
//! Off unless `RATTLEVOTE` names the folder of the journals. `RATTLEVOTE_FIRST_START=1` lets a
//! validator that never voted make its journal. Without a journal and without it, the validator
//! refuses to vote: whether it voted before is for a human to say.
//!
//! `RATTLEVOTE_WATCH` names a folder for the other way: Agave decides, Rattlevote gets the same events
//! beside it, and the two answers are compared. What Rattlevote says is then logged and dropped: there
//! is no way from `Watch` to a signature or to the network.

use {
    crate::{
        commitment::{CommitmentType, update_commitment_cache},
        vote_history::VoteHistory,
        voting_service::BLSOp,
        voting_utils::{
            VoteError, VotingContext, create_and_send_own_vote_message,
            generate_refresh_vote_message,
        },
    },
    agave_votor_messages::{consensus_message::Block, vote::Vote},
    solana_clock::Slot,
    solana_hash::Hash,
    solana_pubkey::Pubkey,
    std::{
        io,
        path::PathBuf,
        sync::Arc,
        time::{Duration, Instant},
    },
    votor_core::{
        Guarded, Lost,
        voter::{Event, Fact},
    },
};

pub fn mine(b: Block) -> votor_core::Block {
    votor_core::Block { slot: b.slot, id: b.block_id.to_bytes() }
}

fn block(b: votor_core::Block) -> Block {
    Block { slot: b.slot, block_id: Hash::new_from_array(b.id) }
}

fn vote(v: votor_core::Vote) -> Vote {
    match v {
        votor_core::Vote::Notarize(b) => Vote::new_notarization_vote(block(b)),
        votor_core::Vote::Finalize(slot) => Vote::new_finalization_vote(slot),
        votor_core::Vote::Skip(slot) => Vote::new_skip_vote(slot),
        votor_core::Vote::NotarFallback(b) => Vote::new_notarization_fallback_vote(block(b)),
        votor_core::Vote::SkipFallback(slot) => Vote::new_skip_fallback_vote(slot),
    }
}

fn path(me: &Pubkey) -> Option<PathBuf> {
    let dir = std::env::var_os("RATTLEVOTE")?;
    Some(PathBuf::from(dir).join(format!("{me}.journal")))
}

fn why(lost: Lost) -> io::Error {
    match lost {
        Lost::Io(e) => e,
        Lost::Unreadable => io::Error::new(io::ErrorKind::InvalidData, "the journal is damaged"),
        Lost::WrongOwner => {
            io::Error::new(io::ErrorKind::InvalidData, "the journal of another validator")
        }
    }
}

/// What the journal holds, as Agave's history. None when Rattlevote is off or there is no journal.
pub fn history(me: &Pubkey) -> io::Result<Option<VoteHistory>> {
    let Some(path) = path(me) else { return Ok(None) };
    if !path.try_exists()? {
        return Ok(None);
    }
    let ours = Guarded::open(&path, me.to_bytes()).map_err(why)?;
    let mut theirs = VoteHistory::new(*me, 0);
    let root = ours.root();
    theirs.set_root(root);
    for fact in ours.facts() {
        match fact {
            // The genesis block is marked by `initialize_genesis`, it is no vote of ours.
            Fact::Voted(v) if v.slot() >= root && v.slot() > 0 => theirs.add_vote(vote(v)),
            Fact::Certified(b) => theirs.add_block_notarized(block(b)),
            Fact::Ready(slot, parent) => {
                theirs.add_parent_ready(slot, block(parent));
            }
            Fact::Voted(_) | Fact::Rooted(_) => (),
        }
    }
    Ok(Some(theirs))
}

/// The journal of `me`, to vote from. None when Rattlevote is off.
pub(crate) fn open(me: &Pubkey, genesis: Block, root: Slot) -> io::Result<Option<Guarded>> {
    let Some(path) = path(me) else { return Ok(None) };
    let mut ours = if path.try_exists()? {
        Guarded::open(&path, me.to_bytes()).map_err(why)?
    } else if std::env::var("RATTLEVOTE_FIRST_START").as_deref() == Ok("1") {
        Guarded::create(&path, me.to_bytes(), mine(genesis))?
    } else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no journal at {}: not voting", path.display()),
        ));
    };
    if root > ours.root() {
        ours.handle(Event::Rooted(root));
    }
    info!("{me}: Rattlevote decides, journal {} root {}", path.display(), ours.root());
    Ok(Some(ours))
}

fn ask(vctx: &mut VotingContext, event: Event) -> Result<Vec<Vote>, VoteError> {
    let ours = vctx.rattle.as_mut().expect("Rattlevote is on");
    ours.handle(event);
    let votes = ours.commit().map_err(VoteError::Journal)?;
    Ok(votes.into_iter().map(vote).collect())
}

/// Rattlevote's answer to an event, as signed messages. Its votes are on the disk by then.
pub(crate) fn decide(
    me: &Pubkey,
    event: Event,
    vctx: &mut VotingContext,
    votes: &mut Vec<BLSOp>,
) -> Result<(), VoteError> {
    for vote in ask(vctx, event)? {
        info!("{me}: Rattlevote: {vote:?}");
        vctx.vote_history.add_vote(vote);
        if let Some(message) = create_and_send_own_vote_message(vote, vctx, true)? {
            votes.push(BLSOp::PushVote { vote: Arc::new(message) });
        }
        if vote.is_notarization() {
            let (kind, slot) = (CommitmentType::Notarize, vote.slot());
            update_commitment_cache(me, kind, slot, &vctx.commitment_sender);
        }
    }
    Ok(())
}

/// The votes to send again.
pub(crate) fn again(
    me: &Pubkey,
    finalized: Slot,
    vctx: &mut VotingContext,
    votes: &mut Vec<BLSOp>,
) -> Result<(), VoteError> {
    let mut messages = Vec::new();
    for vote in ask(vctx, Event::Standstill(finalized))? {
        info!("{me}: Rattlevote, again: {vote:?}");
        if let Some(message) = generate_refresh_vote_message(vote, vctx)? {
            messages.push(Arc::new(message));
        }
    }
    if !messages.is_empty() {
        votes.push(BLSOp::RefreshVotes { votes: messages });
    }
    Ok(())
}

/// Rattlevote beside Agave: same events, and nothing leaves.
pub(crate) struct Watch {
    journal: Guarded,
    /// The answers to the event in hand.
    ours: Vec<Vote>,
    pub(crate) theirs: Vec<Vote>,
    events: u64,
    votes: u64,
    differences: u64,
    slowest: Duration,
    told: Instant,
}

/// None when nobody asked to watch. Agave saves no history when it does not vote, so after a restart
/// it starts afresh: then so do we, and the old journal is put aside.
pub(crate) fn watch(
    me: &Pubkey,
    genesis: Block,
    root: Slot,
    afresh: bool,
) -> io::Result<Option<Watch>> {
    let Some(dir) = std::env::var_os("RATTLEVOTE_WATCH") else { return Ok(None) };
    if std::env::var_os("RATTLEVOTE").is_some() {
        return Err(io::Error::other("RATTLEVOTE and RATTLEVOTE_WATCH: choose one"));
    }
    let path = PathBuf::from(dir).join(format!("{me}.watch"));
    if afresh && path.try_exists()? {
        let old = (1..).map(|n| path.with_extension(format!("watch-{n}")));
        let free = old.into_iter().find(|p| !p.exists()).expect("a free name");
        std::fs::rename(&path, free)?;
    }
    let mut journal = if path.try_exists()? {
        Guarded::open(&path, me.to_bytes()).map_err(why)?
    } else {
        Guarded::create(&path, me.to_bytes(), mine(genesis))?
    };
    if root > journal.root() {
        journal.handle(Event::Rooted(root));
    }
    info!("{me}: Rattlevote watches, afresh {afresh}, root {}, sends nothing", journal.root());
    Ok(Some(Watch {
        journal,
        ours: Vec::new(),
        theirs: Vec::new(),
        events: 0,
        votes: 0,
        differences: 0,
        slowest: Duration::ZERO,
        told: Instant::now(),
    }))
}

impl Watch {
    pub(crate) fn see(&mut self, event: Event) -> io::Result<()> {
        let start = Instant::now();
        self.journal.handle(event);
        let votes = self.journal.commit()?;
        self.slowest = self.slowest.max(start.elapsed());
        self.ours.extend(votes.into_iter().map(vote));
        Ok(())
    }

    /// After each event of Agave's. `again`: old votes, which come in no special order.
    pub(crate) fn compare(&mut self, me: &Pubkey, again: bool) {
        let (mut ours, mut theirs) =
            (std::mem::take(&mut self.ours), std::mem::take(&mut self.theirs));
        if again {
            ours.sort_by_key(|v| format!("{v:?}"));
            theirs.sort_by_key(|v| format!("{v:?}"));
        }
        self.events += 1;
        self.votes += ours.len() as u64;
        if !again {
            for vote in &ours {
                info!("{me}: Rattlevote would vote: {vote:?}");
            }
        }
        if ours != theirs {
            self.differences += 1;
            error!("{me}: Rattlevote DIFFERS: ours {ours:?}, Agave's {theirs:?}");
        }
        if self.told.elapsed() > Duration::from_secs(10) {
            self.told = Instant::now();
            info!(
                "{me}: Rattlevote watched {} events, {} votes, {} differences, root {}, journal {} \
                 bytes, slowest {} us",
                self.events,
                self.votes,
                self.differences,
                self.journal.root(),
                self.journal.journal_size(),
                self.slowest.as_micros()
            );
            self.slowest = Duration::ZERO;
        }
    }
}

/// Shows an event to the one who watches, if there is one. Agave goes on even if our disk fails.
pub(crate) fn show(vctx: &mut VotingContext, event: Event) {
    if let Some(watch) = &mut vctx.watch
        && let Err(e) = watch.see(event)
    {
        error!("Rattlevote stops watching: {e}");
        vctx.watch = None;
    }
}
