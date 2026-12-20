//! Rattlevote as the one that decides in this validator: which votes to cast, and when they may leave.
//! Agave keeps the network, the signatures, the clocks and the roots. Its own `VoteHistory` follows
//! what Rattlevote cast: its asserts are a second judge, and nothing is decided with it.
//!
//! Off unless `RATTLEVOTE` names the folder of the journals. Without a journal there, the validator
//! refuses to vote: whether it voted before is for a human to say. An empty file `<identity>.first`
//! says that it never voted, or only with the Agave of this ledger. With a slot number in it, it says
//! that every vote so far is for an earlier slot. It counts once: it goes away when the journal is
//! made.
//!
//! The chain is a witness too: if it holds a vote of ours that the journal does not know, the journal
//! is an old copy, or someone else votes with our identity, and we stop. So after a start we first
//! catch up with the chain, and hear what it holds of us, before any vote.
//!
//! Agave's own history file is kept up to date, after the journal, so that one can go back to Agave.
//!
//! `RATTLEVOTE_WATCH` names a folder for the other way: Agave decides, Rattlevote gets the same events
//! beside it, and the two answers are compared. What Rattlevote says is then logged and dropped: there
//! is no way from `Watch` to a signature or to the network.

use {
    crate::{
        commitment::{CommitmentType, update_commitment_cache},
        vote_history::{VoteHistory, VoteHistoryError},
        vote_history_storage::VoteHistoryStorage,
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
    solana_runtime::bank::Bank,
    std::{
        fs::{self, File},
        io,
        path::{Path, PathBuf},
        sync::Arc,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    },
    votor_core::{
        Answer, Guarded, Linked, Lost, Start,
        voter::{Event, Fact},
    },
};

pub fn mine(b: Block) -> votor_core::Block {
    votor_core::Block { slot: b.slot, id: *b.block_id.as_bytes() }
}

fn block(b: votor_core::Block) -> Block {
    Block { slot: b.slot, block_id: Hash::new_from_array(b.id).into() }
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

/// Agave's vote as one of ours. None for a genesis vote, which we don't cast.
fn ours(v: &Vote) -> Option<votor_core::Vote> {
    Some(match v {
        Vote::Notarize(v) => votor_core::Vote::Notarize(mine(v.block)),
        Vote::Finalize(v) => votor_core::Vote::Finalize(v.slot),
        Vote::Skip(v) => votor_core::Vote::Skip(v.slot),
        Vote::NotarizeFallback(v) => votor_core::Vote::NotarFallback(mine(v.block)),
        Vote::SkipFallback(v) => votor_core::Vote::SkipFallback(v.slot),
        Vote::Genesis(_) => return None,
    })
}

/// What was asked for, as `votor_core::start` judges it. `journal`: there is one. `first`: a human
/// said that this validator may begin without one.
fn start(journal: bool, first: bool) -> Start {
    votor_core::start(
        std::env::var_os("RATTLEVOTE").is_some(),
        std::env::var_os("RATTLEVOTE_WATCH").is_some(),
        journal,
        first,
    )
}

/// `<identity>.journal` and its neighbours, in the folder that `RATTLEVOTE` names.
fn file(me: &Pubkey, kind: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("RATTLEVOTE")?;
    Some(PathBuf::from(dir).join(format!("{me}.{kind}")))
}

/// One program at a time for a journal: two of them would not know of each other's votes. The system
/// lets go of the lock when the program ends, however it ends.
fn hold(journal: &Path) -> io::Result<File> {
    let path = journal.with_extension("lock");
    let lock = File::options().create(true).truncate(false).write(true).open(&path)?;
    lock.try_lock().map_err(|e| {
        io::Error::other(format!("{}: another program has this journal: {e}", path.display()))
    })?;
    Ok(lock)
}

/// The votes that Agave's own file holds for `me`. None if there is no such file.
fn agave(me: &Pubkey, storage: &dyn VoteHistoryStorage) -> Result<Option<Vec<Vote>>, VoteHistoryError> {
    match VoteHistory::restore(storage, me) {
        Ok(theirs) => Ok(Some(theirs.votes_cast_since(0))),
        Err(e) if e.is_file_missing() => Ok(None),
        Err(e) => Err(e),
    }
}

/// Agave's file gets each vote after the journal. If it knows one that the journal does not, Agave
/// voted without us since, and the journal is too old to vote from. Same if the chain, as far as we
/// have it, knows one.
fn up_to_date(
    me: &Pubkey,
    journal: &Guarded,
    seen: Option<Slot>,
    storage: &dyn VoteHistoryStorage,
) -> io::Result<()> {
    let theirs = match agave(me, storage) {
        Ok(theirs) => theirs.unwrap_or_default(),
        // Agave does not wait for the disk: after a power cut its file can be spoiled, not ours.
        Err(e) => {
            warn!("{me}: Agave's vote history cannot be read, the journal goes alone: {e}");
            Vec::new()
        }
    };
    let facts = journal.facts();
    for vote in theirs.iter().filter(|v| v.slot() >= journal.root()) {
        if let Some(vote) = ours(vote)
            && !facts.contains(&Fact::Voted(vote))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the journal is too old: Agave's vote history holds {vote:?}, and it does not"),
            ));
        }
    }
    let last = last(journal);
    match seen {
        Some(seen) if seen > last => Err(cast_elsewhere(seen, last)),
        _ => Ok(()),
    }
}

/// The last slot in which the chain saw a vote of `me`. None if this account votes for another one.
pub fn on_chain(bank: &Bank, vote_account: &Pubkey, me: &Pubkey) -> Option<Slot> {
    let account = bank.get_vote_account(vote_account)?;
    let state = account.vote_state_view();
    if state.node_pubkey() != me { None } else { state.last_voted_slot() }
}

/// The last slot that a journal answers for. Every vote is in it before it leaves, so the chain can
/// show no later one, unless it was cast without this journal.
fn last(journal: &Guarded) -> Slot {
    let votes = journal.facts().into_iter().filter_map(|fact| match fact {
        Fact::Voted(vote) => Some(vote.slot()),
        _ => None,
    });
    votes.max().unwrap_or(0).max(journal.root())
}

fn cast_elsewhere(seen: Slot, last: Slot) -> io::Error {
    let text = format!(
        "the chain holds a vote of ours in slot {seen}, and the journal ends at {last}: it is an old \
         copy, or another validator votes with this identity. Not voting"
    );
    io::Error::new(io::ErrorKind::InvalidData, text)
}

/// Before a change of identity: could `me` vote here? An error leaves the validator as it was.
/// False when the journal is yet to be made, or when Rattlevote does not decide.
pub fn ready(
    me: &Pubkey,
    seen: Option<Slot>,
    storage: &dyn VoteHistoryStorage,
) -> io::Result<bool> {
    let (Some(path), Some(first)) = (file(me, "journal"), file(me, "first")) else {
        return Ok(false);
    };
    match start(path.try_exists()?, first.try_exists()?) {
        Start::Decide => {
            let _lock = hold(&path)?;
            let journal = Guarded::open(&path, me.to_bytes()).map_err(why)?;
            up_to_date(me, &journal, seen, storage)?;
            Ok(true)
        }
        Start::Refuse => Err(refuse(&path)),
        Start::DecideFirst => {
            first_slot(me, &first, 0, seen, storage)?;
            Ok(false)
        }
        Start::Off | Start::Watch => Ok(false),
    }
}

fn refuse(path: &Path) -> io::Error {
    if std::env::var_os("RATTLEVOTE_WATCH").is_some() {
        return io::Error::other("RATTLEVOTE and RATTLEVOTE_WATCH: choose one");
    }
    let first = path.with_extension("first");
    let text = format!(
        "no journal at {}: not voting. Only if this validator never voted, or if the last to vote \
         with it was the Agave of this ledger: make an empty file {}. Otherwise write in it a slot later than all its votes",
        path.display(),
        first.display()
    );
    io::Error::new(io::ErrorKind::NotFound, text)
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
    let Some(path) = file(me, "journal") else { return Ok(None) };
    if !path.try_exists()? {
        return Ok(None);
    }
    let _lock = hold(&path)?;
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

/// The one that decides, and its hold on the journal.
pub(crate) struct Decider {
    journal: Linked,
    /// The last slot that it answers for.
    last: Slot,
    /// The chain holds this vote of ours, and we never cast it.
    stranger: Option<Slot>,
    /// No vote before this slot, after a start without a journal.
    from: Slot,
    /// After a start, until we have caught up.
    waits: Option<Waits>,
    _lock: File,
}

/// A vote in an old slot helps nobody. But if the journal is an old copy, it can contradict a vote
/// that the chain is about to show us.
struct Waits {
    /// In seconds, as the clock of the chain.
    began: i64,
    root: Slot,
    since: Instant,
    told: Instant,
    /// The last final block that we heard of. While it is past our root, the network goes on without
    /// us.
    finalized: Slot,
    /// What came in the meantime, to be decided after.
    events: Vec<Event>,
}

/// We have caught up when our root is a block made this many seconds after we began. The chain needs 8
/// slots, about 2 seconds, to show a vote: by then it has those that were cast before we began.
const AFTER: i64 = 6;
/// Or when the root did not move for so long and no later block is final: then the whole network waits,
/// maybe for our vote.
const STILL: Duration = Duration::from_secs(30);

impl Waits {
    fn over(&mut self, bank: &Bank) -> bool {
        if bank.slot() > self.root {
            (self.root, self.since) = (bank.slot(), Instant::now());
        }
        if self.told.elapsed() > STILL {
            self.told = Instant::now();
            let (root, finalized) = (self.root, self.finalized);
            warn!("Rattlevote waits to catch up: root {root}, final block {finalized}");
        }
        bank.clock().unix_timestamp >= self.began.saturating_add(AFTER)
            || (self.since.elapsed() > STILL && self.finalized <= self.root)
    }
}

fn slot(event: &Event) -> Slot {
    match event {
        Event::Replayed { block, .. } | Event::Notarized(block) | Event::SafeToNotar(block) => {
            block.slot
        }
        Event::ParentReady { slot, .. }
        | Event::FirstShred(slot)
        | Event::LeaderTimeout(slot)
        | Event::Timeout(slot)
        | Event::SafeToSkip(slot)
        | Event::Standstill(slot)
        | Event::Rooted(slot) => *slot,
    }
}

impl Decider {
    /// Agave makes a final block its root once we voted in its slot. Where we keep silent no vote will
    /// come, and the root has to move all the same.
    pub(crate) fn silent(&self, slot: Slot) -> bool {
        self.waits.is_some() || slot < self.from
    }

    pub(crate) fn finalized(&mut self, slot: Slot) {
        if let Some(waits) = &mut self.waits {
            waits.finalized = waits.finalized.max(slot);
        }
    }

    /// It only forgets: no vote comes out, and the next record that is saved tells it. `seen` is what
    /// the chain last saw of us.
    pub(crate) fn rooted(&mut self, root: Slot, seen: Option<Slot>) {
        if let Some(seen) = seen.filter(|seen| *seen > self.last) {
            self.stranger = Some(seen);
        }
        self.journal.tell(Event::Rooted(root));
        if let Some(waits) = &mut self.waits {
            waits.events.retain(|event| slot(event) > root);
        }
    }
}

/// How far after Agave's last known vote we begin: about a minute. Agave does not wait for the disk,
/// so after a power cut its file can lack the last votes.
const CLEAR: Slot = 300;

/// Where a validator without a journal may begin, from the word of the human in the file `first`.
/// None: at the genesis block, for it never voted.
fn first_slot(
    me: &Pubkey,
    first: &Path,
    root: Slot,
    seen: Option<Slot>,
    storage: &dyn VoteHistoryStorage,
) -> io::Result<Option<Slot>> {
    let voted = agave(me, storage).map_err(|e| {
        io::Error::other(format!("Agave's vote history cannot be read, not voting: {e}"))
    })?;
    let voted = voted.unwrap_or_default().iter().map(|v| v.slot()).max();
    let known = voted.max(seen);
    let said = fs::read_to_string(first)?;
    if !said.trim().is_empty() {
        let from = said.trim().parse().ok().filter(|from| Some(*from) > known);
        return from.map(Some).ok_or_else(|| {
            let first = first.display();
            io::Error::other(format!("{first}: not a slot later than our last known vote, {known:?}"))
        });
    }
    match (voted, seen) {
        (None, None) => Ok(None),
        // The word said "never", and the chain says otherwise.
        (None, Some(seen)) => Err(cast_elsewhere(seen, 0)),
        (Some(voted), seen) => {
            Ok(Some(voted.max(seen.unwrap_or(0)).max(root).saturating_add(CLEAR)))
        }
    }
}

/// The journal of `me`, to vote from. None when Rattlevote is off.
pub(crate) fn open(
    me: &Pubkey,
    genesis: Block,
    root: Slot,
    seen: Option<Slot>,
    storage: &dyn VoteHistoryStorage,
) -> io::Result<Option<Decider>> {
    let (Some(path), Some(first)) = (file(me, "journal"), file(me, "first")) else {
        return Ok(None);
    };
    let _lock = hold(&path)?;
    let journal = match start(path.try_exists()?, first.try_exists()?) {
        Start::Off | Start::Watch => return Ok(None),
        Start::Decide => {
            let journal = Guarded::open(&path, me.to_bytes()).map_err(why)?;
            up_to_date(me, &journal, seen, storage)?;
            journal
        }
        Start::DecideFirst => {
            let from = first_slot(me, &first, root, seen, storage)?;
            match from {
                None => Guarded::create(&path, me.to_bytes(), mine(genesis))?,
                Some(from) => {
                    info!("{me}: Rattlevote takes over, silent before slot {from}");
                    Guarded::resume(&path, me.to_bytes(), from)?
                }
            }
        }
        Start::Refuse => return Err(refuse(&path)),
    };
    // The word of the human was for this once.
    if first.try_exists()? {
        fs::remove_file(&first)?;
        File::open(first.parent().unwrap_or(Path::new(".")))?.sync_all()?;
    }
    let (last, from) = (last(&journal), journal.root());
    // At the genesis block, there is nothing to catch up with.
    let began = SystemTime::now().duration_since(UNIX_EPOCH).map_or(i64::MAX, |d| d.as_secs() as i64);
    let now = Instant::now();
    let waits = (root > genesis.slot).then_some(Waits {
        began,
        root,
        since: now,
        told: now,
        finalized: 0,
        events: Vec::new(),
    });
    let mut journal = Linked::new(journal, true);
    if root > journal.root() {
        journal.tell(Event::Rooted(root));
    }
    info!("{me}: Rattlevote decides, journal {} root {}", path.display(), journal.root());
    Ok(Some(Decider { journal, last, stranger: None, from, waits, _lock }))
}

fn ask(vctx: &mut VotingContext, event: Event) -> Result<Vec<Vote>, VoteError> {
    let ours = vctx.rattle.as_mut().expect("Rattlevote is on");
    if let Some(seen) = ours.stranger {
        return Err(VoteError::Journal(cast_elsewhere(seen, ours.last)));
    }
    match ours.journal.answer(event).map_err(VoteError::Journal)? {
        Answer::Send(votes) => {
            ours.last = votes.iter().map(|v| v.slot()).fold(ours.last, Slot::max);
            Ok(votes.into_iter().map(vote).collect())
        }
        // Proved not to happen here: this one decides, and `Silent` came out as an error.
        Answer::Say(_) | Answer::Silent => {
            Err(VoteError::Journal(io::Error::other("no vote that may be signed")))
        }
    }
}

/// Whether to leave this event for later. When the wait is over, what came before is decided first.
fn later(
    me: &Pubkey,
    event: Event,
    vctx: &mut VotingContext,
    votes: &mut Vec<BLSOp>,
) -> Result<bool, VoteError> {
    let bank = vctx.sharable_banks.root();
    let ours = vctx.rattle.as_mut().expect("Rattlevote is on");
    let Some(waits) = &mut ours.waits else { return Ok(false) };
    if !waits.over(&bank) {
        if !matches!(event, Event::Standstill(_)) {
            waits.events.push(event);
        }
        return Ok(true);
    }
    let events = std::mem::take(&mut waits.events);
    ours.waits = None;
    let seen = on_chain(&bank, &vctx.vote_account_pubkey, me);
    if let Some(seen) = seen.filter(|seen| *seen > ours.last) {
        ours.stranger = Some(seen);
    }
    info!("{me}: Rattlevote has caught up, root {}, the chain holds {seen:?}", bank.slot());
    for event in events {
        cast(me, event, vctx, votes)?;
    }
    Ok(false)
}

/// Rattlevote's answer to an event, as signed messages. Its votes are on the disk by then.
pub(crate) fn decide(
    me: &Pubkey,
    event: Event,
    vctx: &mut VotingContext,
    votes: &mut Vec<BLSOp>,
) -> Result<(), VoteError> {
    if later(me, event, vctx, votes)? { Ok(()) } else { cast(me, event, vctx, votes) }
}

fn cast(
    me: &Pubkey,
    event: Event,
    vctx: &mut VotingContext,
    votes: &mut Vec<BLSOp>,
) -> Result<(), VoteError> {
    let new = ask(vctx, event)?;
    for vote in &new {
        vctx.vote_history.add_vote(*vote);
    }
    if !new.is_empty() {
        vctx.vote_history.save(vctx.vote_history_storage.as_ref(), &vctx.identity_keypair)?;
    }
    for vote in new {
        info!("{me}: Rattlevote: {vote:?}");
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
    if later(me, Event::Standstill(finalized), vctx, votes)? {
        return Ok(());
    }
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
    journal: Linked,
    _lock: File,
    /// The answers to the event in hand.
    ours: Vec<votor_core::Vote>,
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
    // `open` refuses if both were asked for; whatever it did, this one goes on only to look.
    if start(false, false) != Start::Watch {
        return Err(io::Error::other("RATTLEVOTE and RATTLEVOTE_WATCH: choose one"));
    }
    let path = PathBuf::from(dir).join(format!("{me}.watch"));
    let _lock = hold(&path)?;
    if afresh && path.try_exists()? {
        let old = (1..).map(|n| path.with_extension(format!("watch-{n}")));
        let free = old.into_iter().find(|p| !p.exists()).expect("a free name");
        fs::rename(&path, free)?;
    }
    let journal = if path.try_exists()? {
        Guarded::open(&path, me.to_bytes()).map_err(why)?
    } else {
        Guarded::create(&path, me.to_bytes(), mine(genesis))?
    };
    let mut journal = Linked::new(journal, false);
    if root > journal.root() {
        journal.tell(Event::Rooted(root));
    }
    info!("{me}: Rattlevote watches, afresh {afresh}, root {}, sends nothing", journal.root());
    Ok(Some(Watch {
        journal,
        _lock,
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
        let answer = self.journal.answer(event)?;
        self.slowest = self.slowest.max(start.elapsed());
        // Proved to be `Say`: this one looks on.
        if let Answer::Say(votes) = answer {
            self.ours.extend(votes);
        }
        Ok(())
    }

    /// After each event of Agave's. `again`: old votes, which come in no special order.
    pub(crate) fn compare(&mut self, me: &Pubkey, again: bool) {
        let (mut ours, theirs) = (std::mem::take(&mut self.ours), std::mem::take(&mut self.theirs));
        let all = theirs.len();
        let mut theirs: Vec<_> = theirs.iter().filter_map(self::ours).collect();
        let known = theirs.len() == all;
        if again {
            ours.sort_by_key(|v| format!("{v:?}"));
            theirs.sort_by_key(|v| format!("{v:?}"));
        }
        self.events += 1;
        self.votes += ours.len() as u64;
        if !again {
            for vote in &ours {
                info!("{me}: Rattlevote would vote: {:?}", self::vote(*vote));
            }
        }
        if !known || !votor_core::same_votes(&ours, &theirs) {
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
