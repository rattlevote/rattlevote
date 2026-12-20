# Rattlevote inside a real validator

This puts Rattlevote in a copy of Agave 4.5.1, then runs a private network of 4 such validators on one machine, with test money only. **It is an experiment. Do not run it on a public network.**

Agave keeps the network, the signatures, the clocks and the roots. Rattlevote takes every voting decision and keeps the only record of the votes. Agave's own history follows what Rattlevote cast: its asserts are a second judge.

| File | Contents |
|---|---|
| [`rattle.rs`](rattle.rs) | Turns Agave's events into ours and our votes into Agave's, and calls [`core/link`](../core/link), which is proved |
| [`apply.py`](apply.py) | Puts it in a copy of Agave 4.5.1 |
| [`net.py`](net.py) | Runs the 4 validators, stops them, and looks for contradictions in all the votes logged |

## What was tried

On 20 December 2026, with Agave 4.5.1 and the proved link, on 16 threads of a larger Linux server:

| Run | Final slots | Contradictory votes |
|---|---|---|
| Rattlevote decides, 150 s, `kill -9` on each validator in turn | 495 | 0. Each one voted again |
| Same, `kill -9` on all 4 at once | 127, then 142 after a new start | 0. Each one voted again |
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
| 4 validators that vote, 175 s | 4,253 | 0 |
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

## What this does not show

- `kill -9` stops the program, not the machine: what the system had in memory still reaches the disk. No machine was unplugged.
- All 4 validators share one machine, with no real network delay, no attacker and almost no transactions.
- Which votes may be signed, and that they are saved first, is proved in [`core/link`](../core/link). What `rattle.rs` and `apply.py` add is tested, not proved: the translation of events and votes, and the places in Agave from which it is called.
- A change of identity while running and a move from the old consensus were not tried.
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
```

`RATTLEVOTE=<folder>` turns Rattlevote on and says where the journals go. `RATTLEVOTE_FIRST_START=1` lets a validator that never voted make its journal. Without a journal and without that word from a human, it refuses to vote.
