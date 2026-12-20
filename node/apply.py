"""Puts Rattlevote in a copy of Agave 4.5.1: python3 apply.py <agave folder> <votor core folder>"""
import shutil, sys
from pathlib import Path
agave, core = Path(sys.argv[1]), Path(sys.argv[2]).resolve()
def edit(name, *pairs):
    p = agave / name; t = p.read_text()
    for old, new in pairs:
        assert t.count(old) == 1, (name, t.count(old), old)
        t = t.replace(old, new)
    p.write_text(t)
shutil.copy(Path(__file__).with_name("rattle.rs"), agave / "votor/src/rattle.rs")
edit("votor/Cargo.toml", ("wincode = { workspace = true, features = [\"alloc\"] }\n",
     f"votor-core = {{ path = \"{core}\" }}\nwincode = {{ workspace = true, features = [\"alloc\"] }}\n"))
edit("votor/src/lib.rs", ("pub mod vote_history;\n", "pub mod rattle;\npub mod vote_history;\n"))
edit("votor/src/voting_utils.rs",
  ("    SavedVoteHistoryError(#[from] VoteHistoryError),\n", "    SavedVoteHistoryError(#[from] VoteHistoryError),\n    #[error(\"Rattlevote's journal: {0}\")]\n    Journal(std::io::Error),\n"),
  ("    pub(crate) vote_history: VoteHistory,\n", "    pub(crate) vote_history: VoteHistory,\n    /// When it is here, it decides, and `vote_history` follows.\n    pub(crate) rattle: Option<crate::rattle::Decider>,\n    /// When it is here, it only looks on.\n    pub(crate) watch: Option<crate::rattle::Watch>,\n"),
  ("    context.vote_history.add_vote(vote);\n", "    context.vote_history.add_vote(vote);\n    if let Some(watch) = &mut context.watch {\n        watch.theirs.push(vote);\n    }\n"))
edit("votor/src/votor.rs", ("            vote_history,\n            vote_account_pubkey", "            vote_history,\n            rattle: None,\n            watch: None,\n            vote_account_pubkey"))
edit("core/src/validator.rs", ("    match VoteHistory::restore(config.vote_history_storage.as_ref(), identity) {\n",
 """    if let Some(vote_history) = agave_votor::rattle::history(identity)
        .map_err(|err| format!("Rattlevote's journal of {identity}: {err}"))?
    {
        return Ok(vote_history);
    }
    match VoteHistory::restore(config.vote_history_storage.as_ref(), identity) {
"""))
# A change of identity that Rattlevote would refuse is refused before anything changes.
edit("validator/src/admin_rpc_service.rs",
 ("            if require_vote_history {\n                let should_require_vote_history = {\n", """            let seen = {
                let bank = post_init.bank_forks.read().unwrap().working_bank();
                agave_votor::rattle::on_chain(&bank, &post_init.vote_account, &new_identity)
            };
            let storage = meta.vote_history_storage.as_ref();
            let journal = old_identity != new_identity
                && agave_votor::rattle::ready(&new_identity, seen, storage)
                    .map_err(|err| {
                        jsonrpc_core::error::Error::invalid_params(format!(
                            "Rattlevote cannot vote as {new_identity}: {err}"
                        ))
                    })?;
            if require_vote_history && !journal {
                let should_require_vote_history = {
"""))
E_ = "votor/src/event_handler.rs"
edit(E_,
 ("                let votes = Self::handle_event(\n", "                let again = matches!(event, VotorEvent::Standstill(_));\n                let votes = Self::handle_event(\n"),
 ("                event_processing_time.stop();\n", "                event_processing_time.stop();\n                if let Some(watch) = &mut vctx.watch {\n                    watch.compare(&local_context.my_pubkey, again);\n                }\n"),
 ("""        let mut votes = vec![];
        match event {
""", """        let mut votes = vec![];
        // The parents that are ready and the roots are shown where Agave deals with them.
        let seen = match &event {
            VotorEvent::Block(CompletedBlock { bank, .. }) => {
                let (block, parent) = Self::get_block_parent_block(bank);
                Some(Event::Replayed {
                    block: rattle::mine(block),
                    parent: rattle::mine(parent),
                })
            }
            VotorEvent::BlockNotarized(block) => Some(Event::Notarized(rattle::mine(*block))),
            VotorEvent::FirstShred(slot) => Some(Event::FirstShred(*slot)),
            VotorEvent::TimeoutCrashedLeader(slot) => Some(Event::LeaderTimeout(*slot)),
            VotorEvent::Timeout(slot) => Some(Event::Timeout(*slot)),
            VotorEvent::SafeToNotar(block) => Some(Event::SafeToNotar(rattle::mine(*block))),
            VotorEvent::SafeToSkip(slot) => Some(Event::SafeToSkip(*slot)),
            VotorEvent::Standstill(slot) => Some(Event::Standstill(*slot)),
            _ => None,
        };
        if let Some(seen) = seen {
            rattle::show(vctx, seen);
        }
        match event {
"""),
 ("            info!(\"{my_pubkey}: Refreshing vote {vote:?}\");\n", "            info!(\"{my_pubkey}: Refreshing vote {vote:?}\");\n            if let Some(watch) = &mut voting_context.watch {\n                watch.theirs.push(vote);\n            }\n"),
 ("        event_handler::stats::EventHandlerStats,\n", "        event_handler::stats::EventHandlerStats,\n        rattle,\n"),
 ("    VotingError(#[from] VoteError),\n", "    VotingError(#[from] VoteError),\n    #[error(\"Rattlevote's journal: {0}\")]\n    Journal(std::io::Error),\n"),
 ("            Self::send_vote_history_to_consensus_pool(&local_context.my_pubkey, &mut vctx)?;\n\n            while",
  "            Self::open_journal(&mut vctx, &local_context)?;\n            Self::send_vote_history_to_consensus_pool(&local_context.my_pubkey, &mut vctx)?;\n\n            while"),
 ("    fn handle_parent_ready_event(\n", """    /// Rattlevote takes over, if it is on.
    fn open_journal(
        vctx: &mut VotingContext,
        local_context: &LocalContext,
    ) -> Result<(), EventLoopError> {
        let me = &local_context.my_pubkey;
        let root = vctx
            .vote_history
            .root()
            .max(vctx.sharable_banks.root().slot());
        let seen =
            rattle::on_chain(&vctx.sharable_banks.root(), &vctx.vote_account_pubkey, me);
        vctx.rattle = None;
        vctx.rattle = rattle::open(me, local_context.genesis_block, root, seen, vctx.vote_history_storage.as_ref())
            .inspect_err(|e| error!("{me}: Rattlevote's journal: {e}"))
            .map_err(EventLoopError::Journal)?;
        let afresh = vctx.vote_history.votes_cast_since(0).is_empty();
        vctx.watch = None;
        vctx.watch = rattle::watch(me, local_context.genesis_block, root, afresh)
            .inspect_err(|e| error!("{me}: Rattlevote cannot watch: {e}"))
            .map_err(EventLoopError::Journal)?;
        Ok(())
    }

    fn handle_parent_ready_event(
"""),
 ("        Self::check_pending_blocks(my_pubkey, &mut local_context.pending_blocks, vctx, votes)?;\n        let root_bank",
  """        if vctx.rattle.is_some() {
            let parent = rattle::mine(parent_block);
            rattle::decide(my_pubkey, Event::ParentReady { slot, parent }, vctx, votes)?;
        } else {
            let parent = rattle::mine(parent_block);
            rattle::show(vctx, Event::ParentReady { slot, parent });
            Self::check_pending_blocks(my_pubkey, &mut local_context.pending_blocks, vctx, votes)?;
        }
        let root_bank"""),
 ("                if Self::try_notar(\n                    &local_context.my_pubkey,\n                    block,",
  """                if vctx.rattle.is_some() {
                    let event = Event::Replayed {
                        block: rattle::mine(block),
                        parent: rattle::mine(parent_block),
                    };
                    rattle::decide(&local_context.my_pubkey, event, vctx, &mut votes)?;
                } else if Self::try_notar(
                    &local_context.my_pubkey,
                    block,"""),
 ("                Self::try_final(&local_context.my_pubkey, block, vctx, &mut votes)?;\n",
  """                if vctx.rattle.is_some() {
                    let event = Event::Notarized(rattle::mine(block));
                    rattle::decide(&local_context.my_pubkey, event, vctx, &mut votes)?;
                } else {
                    Self::try_final(&local_context.my_pubkey, block, vctx, &mut votes)?;
                }
"""),
 ("                local_context.received_shred.insert(slot);\n",
  """                local_context.received_shred.insert(slot);
                if vctx.rattle.is_some() {
                    let event = Event::FirstShred(slot);
                    rattle::decide(&local_context.my_pubkey, event, vctx, &mut votes)?;
                }
"""),
 ("""                info!("{}: SetIdentity", local_context.my_pubkey);
""", """                info!("{}: SetIdentity", local_context.my_pubkey);
                let before = vctx.vote_history.node_pubkey;
"""),
 ("""                info!("{}: TimeoutCrashedLeader {slot}", local_context.my_pubkey);
""", """                info!("{}: TimeoutCrashedLeader {slot}", local_context.my_pubkey);
                if vctx.rattle.is_some() {
                    let event = Event::LeaderTimeout(slot);
                    rattle::decide(&local_context.my_pubkey, event, vctx, &mut votes)?;
                    return Ok(votes);
                }
"""),
 ("""                if vctx.vote_history.voted(slot) {
                    return Ok(votes);
                }
""", """                if vctx.rattle.is_some() {
                    let event = Event::Timeout(slot);
                    rattle::decide(&local_context.my_pubkey, event, vctx, &mut votes)?;
                    return Ok(votes);
                }
                if vctx.vote_history.voted(slot) {
                    return Ok(votes);
                }
"""),
 ("""                info!("{}: SafeToNotar {block:?}", local_context.my_pubkey);
""", """                info!("{}: SafeToNotar {block:?}", local_context.my_pubkey);
                if vctx.rattle.is_some() {
                    let event = Event::SafeToNotar(rattle::mine(block));
                    rattle::decide(&local_context.my_pubkey, event, vctx, &mut votes)?;
                    return Ok(votes);
                }
"""),
 ("""                info!("{}: SafeToSkip {slot}", local_context.my_pubkey);
""", """                info!("{}: SafeToSkip {slot}", local_context.my_pubkey);
                if vctx.rattle.is_some() {
                    let event = Event::SafeToSkip(slot);
                    rattle::decide(&local_context.my_pubkey, event, vctx, &mut votes)?;
                    return Ok(votes);
                }
"""),
 ("""                Self::refresh_votes(
                    &local_context.my_pubkey,
                    highest_finalized_slot,
                    vctx,
                    &mut votes,
                )?;
""", """                let me = &local_context.my_pubkey;
                if vctx.rattle.is_some() {
                    rattle::again(me, highest_finalized_slot, vctx, &mut votes)?;
                } else {
                    Self::refresh_votes(me, highest_finalized_slot, vctx, &mut votes)?;
                }
"""),
 ("""                Self::send_vote_history_to_consensus_pool(&local_context.my_pubkey, vctx)?;
            }
        }
        Ok(votes)
""", """                if vctx.vote_history.node_pubkey != before {
                    Self::open_journal(vctx, local_context)?;
                }
                Self::send_vote_history_to_consensus_pool(&local_context.my_pubkey, vctx)?;
            }
        }
        Ok(votes)
"""),
 ("""            vctx.vote_history =
                VoteHistory::restore(ctx.vote_history_storage.as_ref(), &local_context.my_pubkey)
                    .unwrap_or_else(|_| VoteHistory::new(new_pubkey, 0));
""", """            // With Rattlevote, `open_journal` then refuses to go on if there was no journal.
            let kept = rattle::history(&new_pubkey).map_err(VoteHistoryError::IoError)?;
            vctx.vote_history = match kept {
                Some(kept) => kept,
                None => VoteHistory::restore(ctx.vote_history_storage.as_ref(), &new_pubkey)
                    .unwrap_or_else(|_| VoteHistory::new(new_pubkey, 0)),
            };
"""),
 ("use {\n    crate::{\n        commitment::{CommitmentType, update_commitment_cache},\n        common::{blocking_send, nonblocking_send},\n", "use {\n    crate::{\n        commitment::{CommitmentType, update_commitment_cache},\n        common::{blocking_send, nonblocking_send},\n"),
 ("    thiserror::Error,\n};\n\nmod stats;\n", "    thiserror::Error,\n    votor_core::voter::Event,\n};\n\nmod stats;\n"),
)
edit(E_, ("        let bank_forks_r = ctx.bank_forks.read().unwrap();\n        let old_root = bank_forks_r.root().max(vctx", """        if let (Some(ours), Some(block)) = (&mut vctx.rattle, finalized_blocks.last()) {
            ours.finalized(block.slot);
        }
        let bank_forks_r = ctx.bank_forks.read().unwrap();
        let old_root = bank_forks_r.root().max(vctx"""),
 ("                    && vctx.vote_history.voted(block.slot)\n", """                    && (vctx.vote_history.voted(block.slot)
                        || vctx.rattle.as_ref().is_some_and(|ours| ours.silent(block.slot)))
"""))
# The root moves inside `set_root`, for both callers.
edit("votor/src/root_utils.rs", ("    vctx.vote_history.set_root(new_root_slot);\n",
 """    vctx.vote_history.set_root(new_root_slot);
    if let Some(ours) = &mut vctx.rattle {
        let bank = vctx.sharable_banks.root();
        let seen = crate::rattle::on_chain(&bank, &vctx.vote_account_pubkey, my_pubkey);
        ours.rooted(new_root_slot, seen);
    }
    crate::rattle::show(vctx, votor_core::Event::Rooted(new_root_slot));
"""))
