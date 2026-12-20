# Votor's voting rules

Each rule has a number, `R1` to `R21`. The same number stands next to the code in [specs/Spec.antt](specs/Spec.antt). The differences between Agave and the white paper have a `D` number.

**Status on 20 December 2026: the three theorems of the guard are proved with AnTT, for the rules written in `specs/`.** They also hold after a power cut, if votes wait for the disk before they are sent (`specs/Crash.antt`). **The voter in `core/` is proved to send the votes of these rules, and the whole of `core/` to be memory safe. Its journal is proved to hold each vote back until the disk has it, and to read the file back after a stop at any byte. What the disk itself does is assumed.** AnTT checked the proofs on x86-64 Linux and on a Mac.

## Sources

| Short name | Source |
|---|---|
| EH, VH, EV, VU, ST | `agave-votor` 4.3.2: `src/event_handler.rs`, `src/vote_history.rs`, `src/event.rs`, `src/voting_utils.rs`, `src/vote_history_storage.rs`. The number that follows is the line |
| Runtime | Agave's `runtime/src/leader_schedule_utils.rs`, at commit `a2033000`, from which version 4.3.2 was made |
| WP | Alpenglow white paper v1.1, 22 July 2025. "Alg. 1, l. 6" means algorithm 1, line 6 |
| SIMD | SIMD-0326, section "Voting". It summarizes, and refers to the white paper for the details |

Where Agave and the white paper differ, the specification follows **Agave**, since that is what our program is compared with.

## A few words

- **Slot**: a turn in which one validator (the leader) may propose a block.
- **Window**: 4 slots in a row with the same leader.
- **Certificate**: the proof that enough validators voted for the same thing.
- **Root**: the last slot that is settled for good. What comes before it is forgotten.
- **Fallback vote**: `notar_fallback` or `skip_fallback`, a second vote that gets things moving again.

## The basics

| No. | Rule | Agave | Other sources |
|---|---|---|---|
| R1 | There are five votes: `notarize` (I approve this block), `skip` (I skip this slot), `finalize` (this slot is final), and the two fallback votes | VH `add_vote` 200 | WP def. 11, table 5; SIMD |
| R2 | The voting core reacts to events. It looks at neither the network nor the time | EV `VotorEvent`; EH `handle_event` 268 | WP Alg. 1, def. 15 to 17 |
| R3 | It remembers its votes, the certified blocks, the ready parents and the root | VH `VoteHistory` 44 | WP def. 18 |
| R4 | Slots go by windows of 4: 0 to 3, 4 to 7, and so on | Runtime `first_of_consecutive_leader_slots` 73, `last_of_consecutive_leader_slots` 80 | WP Alg. 2, l. 1-2 (without fixing 4) |
| R5 | A vote is first recorded, then written to disk, then sent | VU `insert_vote_and_create_bls_message` 286; EH `event_loop` 116 | D10 |

## When to vote

| No. | Rule | Agave | White paper |
|---|---|---|---|
| R6 | **Finalize**: the block has a notarization certificate, we voted `notarize` for that very block, we have not voted `finalize` yet, and we cast neither `skip` nor a fallback vote in this slot | EH `try_final` 851; VH `bad_window` 177 | Alg. 2, l. 18-21; D7 |
| R7 | **Notarize**: we voted neither `notarize` nor `skip` in this slot, and the parent is right. First slot of a window: that parent is "ready". Other slots: the parent is in the slot just before, and we voted `notarize` for it. Then R6 is tried at once | EH `try_notar` 763 | Alg. 2, l. 7-17; D1, D8 |
| R8 | Waiting blocks are tried again, from the smallest slot to the largest | EH `check_pending_blocks` 818 | Alg. 2, l. 28-30; D5 |
| R9 | **Skip**: skip every slot of the window in which we have not voted yet, from the root on | EH `try_skip_window` 882 | Alg. 2, l. 22-27; D6, D9 |

## What to do on each event

| No. | Event | Reaction | Agave | White paper |
|---|---|---|---|---|
| R10 | Any slot at the root or before it | Ignored. `standstill` is ignored only strictly before the root | EV `should_ignore` 82; EH 183 | D6 |
| R11 | `replayed`: a block was executed and is valid | Try R7. If it works, R8. If not, and we have not voted in this slot, the block waits | EH 279 | Alg. 1, l. 1-5; D5 |
| R12 | `notarized`: a block has its certificate | Record it, then try R6 | EH 351 | Alg. 1, l. 9-11 |
| R13 | `parent_ready`: this parent can be built on | Record it, then R8 | EH `handle_parent_ready_event` 226 | Alg. 1, l. 12-15; D2 |
| R14 | `timeout`: the slot's time is over | If we have not voted in this slot, R9 | EH 401 | Alg. 1, l. 6-8 |
| R15 | `leader_timeout`: no sign of the leader | As R14, unless a first piece of the block came in (`first_shred`) | EH 366 and 392 | D3 |
| R16 | `safe_to_notar`: a fallback vote for this block is safe | R9, then `notar_fallback`, unless we voted `finalize` or already cast this same vote | EH 424 | Alg. 1, l. 16-20; D4 |
| R17 | `safe_to_skip`: a fallback skip is safe | R9, then `skip_fallback`, unless we voted `finalize` or already cast this same vote | EH 447 | Alg. 1, l. 21-25; D4 |
| R18 | `standstill`: nothing has been final for a while | Send again our votes for the slots after the last final slot. No new vote | EH 533, `refresh_votes` 911; VH `votes_cast_since` 163 | Section 3.3, "Standstill" |
| R19 | `rooted`: the root moves forward | Forget what is before it. The disk is written again only at the next vote | VH `set_root` 293; `src/root_utils.rs` `set_root` 39; EH 667 and 947 | D6 |
| R20 | `restart`: the program starts again | Go on from the votes written on disk; waiting blocks are lost | VH `restore` 318; EH `handle_set_identity` 667 | D10 |
| R21 | Start | The genesis block counts as voted for and certified, but its vote is not sent | VH `initialize_genesis` 104 | Absent |

## Where Agave and the white paper differ

| No. | Agave 4.3.2 | White paper v1.1 | Effect |
|---|---|---|---|
| D1 | Slot 1 also follows the "first slot" rule (EH 775) | Only the first slot of the window | Needed, since slot 0 is the genesis |
| D2 | A parent can be recorded as ready in the middle of a window, when joining the network along the way (EH `add_missing_parent_ready` 620) | Only for the first slot (def. 15) | Starts the timers for the rest of the window. See the remark below |
| D3 | One more timer, for a leader that is down (EH 392) | Mentioned as a possible optimization (after def. 17), with no rule | The window can be skipped earlier |
| D4 | A fallback vote is sent only once per block, or per slot (EH 430 and 450) | Algorithm 1 has no such check | No repetition |
| D5 | Several blocks can wait in one slot (EH 57 and 319) | Only one: the latest replaces the other (Alg. 1, l. 5) | Agave can vote where the algorithm has forgotten a block |
| D6 | There is a root: old events are ignored, old votes forgotten, skips start from the root | No root in the voting algorithm; the whole window is skipped | Bounded memory |
| D7 | Refuses a second `finalize` in the same slot (EH 858) | `tryFinal` does not test `ItsOver` (Alg. 2, l. 19) | No repetition |
| D8 | Checks that the parent is in the slot just before (EH 784) | Implied by `state[s−1]` (Alg. 2, l. 11) | None, same rule |
| D9 | A skip does not clear the waiting blocks (EH 882) | It clears them (Alg. 2, l. 27) | None on the votes: R7 refuses them afterwards |
| D10 | Votes are written to disk and read again on restart (VU 286, VH 318) | Voting does not mention a disk | Essential to avoid contradicting itself after a restart |
| D11 | Base delay of 400 ms, for a network assumption Δ of 250 ms (`src/common.rs`) | Suggests 3 Δ, so 750 ms with this Δ (section 2.6) | Outside this step: timers arrive as events |

The SIMD contradicts neither of them on these points: it does not go into this detail.

**Remark on D2.** A comment in Agave (EH 598 to 619) says that a node that joins at slot 9 will vote `notarize` for that slot at once. From my reading of the code, it does not: `try_notar` looks at ready parents only for a first slot, and 9 is not one. The node will go through the `timeout` instead. The specification follows the code, not the comment. The comparison with the real Agave points the same way: 2,992 parents were found ready like this, with no difference in the votes.

## The guard

The statements are in [specs/Guard.antt](specs/Guard.antt). They are about **all** the votes sent since the start, for any sequence of events, restarts included:

1. Never two `notarize` votes for two different blocks of one slot (WP lemma 20).
2. Never `notarize` and `skip` in one slot (WP lemma 20).
3. Never `finalize` together with a `skip` or a fallback vote in one slot, in either order. Lemma 22 of the WP covers the fallback votes; for `skip`, see Alg. 2, l. 19.

Each is also written a second time with the restart in plain sight.

The proofs are in [proofs/](proofs/Guard.antt), about 650 lines. The idea in two sentences: forgotten votes are all before the root, and nothing is ever voted before the root again. For the other slots the history is complete, so the tests made before each vote see all that they need to see.

## After a power cut

The rules above take the disk at its word. A real disk can lose its latest writes when the power is cut. So [specs/Crash.antt](specs/Crash.antt) adds three rules around the vote:

1. Votes wait until the disk confirms that it wrote their record. Only then do they go out.
2. After a power cut, the program goes on from what the disk holds: the last confirmed record, or a later one.
3. If no record can be read, it stays silent. A human can let the validator vote again from a slot **later than every slot it voted in**. No program can check that choice.

Two theorems, proved in [proofs/Crash.antt](proofs/Crash.antt):

- `crash-safe`: the three promises of the guard hold for any sequence of events, crashes, power cuts and lost records.
- `same-votes`: with no failure, this careful version sends exactly the same votes as the original rules.

[specs/CrashExamples.antt](specs/CrashExamples.antt) shows by computation that both shortcuts are dangerous **in these rules**: sending before the disk confirms, and starting from scratch after a lost record.

The program in `core/keeper/` is proved to keep the same promises down to the bytes of its file: `no-vote-against-itself`, in [core/keeper/proofs/Run.antt](core/keeper/proofs/Run.antt). It differs from R19 and R20 in one way: it also writes the file when old votes are sent again and something new was learned, so it can know more after a restart, never less.

What the proofs of the rules assume: a record is written whole or not at all (the program's own proof does without this one), a disk that says "it is written" tells the truth, and a confirmed record stays readable or is declared lost.

## Limits

What the specification assumes or leaves out:

- **The disk, in `specs/Spec.antt`, is reliable.** Agave does not wait until the disk has really written everything (ST 195). This is a deliberate choice: their comment says that waiting costs performance. `specs/Crash.antt` deals with this case.
- **The vote file can be read.** If reading fails during a change of identity, Agave goes on from an empty history (EH 680 to 682), while still bounded by the root of its banks. `specs/Crash.antt` chooses silence.
- **A restart comes between two events,** not in the middle of one.
- **The validator can always vote.** Agave has cases where it records a vote without sending or writing it (VU 293 to 297).
- **One identity only.** Agave's `SetIdentity` event is absent.
- **The outside decides four things:** when a parent is ready, when a fallback vote is safe (WP def. 16), when the root moves forward, when a delay is over. `rooted` stands for what Agave computes on `Finalized`.
- **Agave events with no effect on the votes, absent here:** `BlockNotarFallback` and `ProduceWindow`. So is the `genesis` vote, which serves only for the migration.
- **The program ignores slots more than 100,000 past the root** (about 11 hours), to bound its memory. Neither the rules nor Agave have this limit. Not voting is always safe.
- **Numbers have no bound,** while Agave's slots fit in 64 bits. A block id is seen as a number.

## What was checked

| Check | Result |
|---|---|
| Specification read by AnTT on a Mac (Rattle `3237c149`) | Accepted: 103 declarations, 0 refused. Four mistakes made on purpose in copies were refused |
| Specification and proofs checked by AnTT on x86-64 Linux, without its cache | **Done**: 103 and 106 declarations, 0 refused. With the proofs about the program and its journal, 103 and 420, on a Mac |
| Program compiled by Rattle, with its proofs of memory safety | **Done**, with no change to the program. A copy with one read out of bounds was refused. This does not prove that the program follows the rules |
| The voter against these rules, for any genesis block and any events it listens to | **Proved**: `replay` in [core/voter/src/lib.rt](core/voter/src/lib.rt), through [proofs/Theorem.antt](proofs/Theorem.antt). Ten faults planted in the program were all refused |
| The journal, down to the bytes, through stops and lost files | **Proved**: `commit`, `open` and `history` in [core/keeper/src/lib.rt](core/keeper/src/lib.rt), through [proofs/Keeper.antt](proofs/Keeper.antt) |
| Which votes may be signed, and by whom | **Proved**: `answer`, `signed`, `start` and `same_votes` in [core/link/src/lib.rt](core/link/src/lib.rt). Twelve faults planted in it were all refused |
| Program made by Rattle against the one made by Rust | No difference on 20,000 histories, no contradiction in 100 runs with 499 power cuts |
| Proof of the three theorems, and of the same with a restart | **Done**, accepted by AnTT on a Mac, with the two theorems on power cuts: 106 declarations, 0 refused, no hole, no axiom reported |
| Does each rule that is removed really matter? | Five rules removed one at a time, in copies: the proof is refused each time, and a scenario computed by AnTT does send contradictory votes. The rules: saving to disk, two tests on the root, no `skip_fallback` after `finalize`, no `finalize` after `skip_fallback` |
| Examples in [specs/Examples.antt](specs/Examples.antt) | Computed and accepted by AnTT |
| Python draft: the rules and Agave's code copied by hand, then compared | 33,077 random sequences of events, 0 differences, 0 contradictory votes. The 8 examples give the expected votes |
| **Real Agave 4.5.1 against the program in `core/`** | 42,000 random scenarios, 0 differences. Before, against 4.3.2: 164,000, 0 differences. Details and caveats: [compare/README.md](compare/README.md) |
| The program against a line-by-line transcription of `specs/Spec.antt` | 100,000 scenarios, 6 million events, 0 differences |
| Simulated power cuts, at any byte of the file | About 770 cuts, 86 of them in the middle of a write: no contradictory vote |
| Damaged file | One damaged byte in an old record: it refuses to vote. In the very last record: **it cannot tell it from a power cut** |
| 14 sabotages of the program | 13 caught by the tests. The 14th, no longer waiting for the disk, does not show without really cutting the power |

The Python draft is **not a proof**, is not in this repository, and runs neither the real Agave nor the AnTT files. It serves to spot a misread rule early. Without saving to disk, it does find contradictory votes (3,155 sequences), so it can see them.

To repeat the check, with the `rattle` repository next to this folder and AnTT built:

```bash
../rattle/antt/target/release/antt check proofs
```

This command also checks `specs/`.

The code of `agave-votor` is under the Apache 2.0 license; the rules in `specs/` are derived from it.
