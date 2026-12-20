# Rattlevote inside a real validator

This puts Rattlevote in a copy of Agave 4.5.1, then runs a private network of 4 such validators on one machine, with test money only. **It is an experiment. Do not run it on a public network.**

Agave keeps the network, the signatures, the clocks and the roots. Rattlevote takes every voting decision and keeps the only record of the votes. Agave's own history follows what Rattlevote cast: its asserts are a second judge.

| File | Contents |
|---|---|
| [`rattle.rs`](rattle.rs) | Turns Agave's events into ours and our votes into Agave's, and calls [`core/link`](../core/link), which is proved |
| [`apply.py`](apply.py) | Puts it in a copy of Agave 4.5.1 |
| [`cases.py`](cases.py) | The moments when a validator could forget that it voted, below |
| [`net.py`](net.py) | Runs the 4 validators, stops them, and looks for contradictions in all the votes logged |

## What was tried

On 20 December 2026, with Agave 4.5.1 and the proved link, on 16 threads of a larger Linux server:

| Run | Final slots | Contradictory votes |
|---|---|---|
| Rattlevote decides, 175 s, `kill -9` on each validator in turn | 580 | 0. Each one voted again |
| Same, `kill -9` on all 4 at once | 259, then 304 after a new start | 0. Each one voted again |
| One validator without its journal | | It refuses to vote |

Earlier the same day, with Agave 4.3.2 and a link that was only tested, on a server with 8 virtual cores:

| Run | Final slots | Contradictory votes |
|---|---|---|
| Agave alone, to compare, 75 s | 152 | 0 |
| Rattlevote decides, 75 s | 161 | 0 |
| Same, 165 s, `kill -9` on each validator in turn | 395 | 0. Each one voted again |
| Same, `kill -9` on all 4 at once | 34 before, 75 after | 0. Each one voted again |
| One validator without its journal | | It refuses to vote |

Each run was made once or twice: the 152 and the 161 do not say that one is faster than the other.

## Looking on

With `RATTLEVOTE_WATCH=<folder>`, Agave decides and Rattlevote gets the same events beside it. The two answers are compared after each event. What Rattlevote says is logged and dropped: its code has no way to a signature or to the network. This is meant for a node without the right to vote (`--no-voting`).

With Agave 4.5.1 and the proved link:

| Run | Votes compared | Differences |
|---|---|---|
| 4 validators that vote, 175 s | 4,297 | 0 |
| In the same run, a 5th node without the right to vote, which joined from a snapshot, then again after `kill -9` | 364 | 0 |
| A fault planted in Rattlevote: no `finalize` at each 50th slot | 976 | 7, on all 4 validators, at slots 50 and 100 |

With Agave 4.3.2:

| Run | Votes compared | Differences |
|---|---|---|
| 4 validators that vote, 175 s | 3,271 | 0 |
| In the same run, a 5th node without the right to vote, which joined from a snapshot, then again after `kill -9` | 213 | 0 |
| 4 validators, two of them stopped with `kill -9` | 1,838 | 0 |
| A fault planted in Rattlevote: no `finalize` at each 50th slot | 824 | 7, on all 4 validators, at slots 50 and 100 |

Agave saves no history when it does not vote. After a restart of such a node, both begin afresh, so this does not test our memory across restarts. The runs above do.

On **Solana mainnet**, on 20 December 2026: a node without the right to vote looked on for 3 h 13, with Agave 4.5.1 and the link from before the cases below.

| | |
|---|---|
| Votes compared | 54,268 |
| Differences | 0 |
| Final blocks for which our `notarize` named that block | 48,957 |
| Final blocks for which it named another | 0 |

The network was calm: once the node had caught up, there was no `skip` to decide. Nothing was sent.

## When a validator could forget

A vote saved on the disk is worth nothing if the wrong disk is read. [`cases.py`](cases.py) plays these moments on private networks, and the chain itself says whether the validator votes. All of it passes, with no contradictory vote between all the machines that shared an identity.

| What happens | What it does |
|---|---|
| The identity is changed while running, with no journal for the new one | The change is refused, and it votes on as before |
| The identity goes to a second machine with its journal | The second one votes, the first one no longer does |
| It comes back, and the journal there is an old copy | Refused: the chain holds later votes |
| Same, but the machine was off and does not know it yet | It casts no vote before it has caught up with the chain |
| A human says "it never voted", and it did | Refused: the chain says otherwise |
| Two programs for one journal | The second one is refused |
| No room left on the disk | It stops, with no vote sent without its record. It votes again once there is room |
| One damaged bit in an old record, or the journal of another validator | Refused |
| The whole ledger is lost, but not the journal | It takes a snapshot from the others and votes again |
| From Agave to Rattlevote | It reads Agave's history file, and waits 300 slots after the last vote in it |
| Back to Agave | Agave votes at once: its file was kept up to date |
| To Rattlevote again, with the journal from before | Refused: Agave's file holds later votes |
| The journal is lost | It votes only from a slot that a human gives, later than all known votes |

The price: after each start or change of identity it keeps silent for about 7 seconds, until the chain has gone past the moment it began. While it keeps silent, a final block moves its root without its vote, which Agave alone does not allow.

Writing these tests found five faults in our link, now corrected. The worst: a machine that came back with an old journal voted again in slots where the other machine had voted.

**What no program can see**: two machines that begin at the same time with copies of one journal. Never run two validators with one identity.


- `kill -9` stops the program, not the machine: what the system had in memory still reaches the disk. No machine was unplugged.
- All 4 validators share one machine, with no real network delay, no attacker and almost no transactions.
- Which votes may be signed, and that they are saved first, is proved in [`core/link`](../core/link). What `rattle.rs` and `apply.py` add is tested, not proved: the translation of events and votes, and the places in Agave from which it is called.
- The move from the old consensus was not tried: mainnet has already made it.
- These checks around the journal are in `rattle.rs`: tested, not proved. One of them was never seen at work: the one that stops a machine which catches up and then finds votes that it does not know. In the test, Agave could not catch up, because it does not take back blocks made elsewhere under its own identity, so the machine kept silent.
- Agave also refuses to start, by default, when a validator that voted has lost its history. That lock was off in the last run, to try ours.

## Do it again

On x86-64 Linux, with what Agave needs to build, Rust 1.99.1 and about 30 GB of disk:

```bash
git clone --depth 1 --branch v4.5.1 https://github.com/anza-xyz/agave
python3 node/apply.py agave core
(cd agave && cargo +1.99.1 build --release -p agave-validator -p solana-genesis -p solana-keygen)
python3 node/net.py agave run-1 rattle 165 --kill
python3 node/net.py agave run-2 rattle 40 --worst
python3 node/net.py agave run-3 watch 175 --observer
for c in swap disk adopt ledger; do python3 node/cases.py agave run-$c $c; done   # disk: as root
```

`RATTLEVOTE=<folder>` turns Rattlevote on and says where the journals go. Without a journal, it refuses to vote until a human makes a file `<identity>.first` in that folder:

- empty, if this validator never voted, or only with the Agave of this ledger;
- with a slot number in it, if its journal is lost: a slot later than every vote it ever cast.

The file counts once, and goes away when the journal is made.
