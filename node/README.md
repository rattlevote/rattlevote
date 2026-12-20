# Rattlevote inside a real validator

This puts Rattlevote in a copy of Agave 4.3.2, then runs a private network of 4 such validators on one machine, with test money only. **It is an experiment. Do not run it on a public network.**

Agave keeps the network, the signatures, the clocks and the roots. Rattlevote takes every voting decision and keeps the only record of the votes. Agave's own history follows what Rattlevote cast: its asserts are a second judge.

| File | Contents |
|---|---|
| [`rattle.rs`](rattle.rs) | The link between the two: events in, votes out once the journal holds them |
| [`apply.py`](apply.py) | Puts it in a copy of Agave 4.3.2 |
| [`net.py`](net.py) | Runs the 4 validators, stops them, and looks for contradictions in all the votes logged |

## What was tried

On 20 December 2026, on a Linux server with 8 virtual cores:

| Run | Final slots | Contradictory votes |
|---|---|---|
| Agave alone, to compare, 75 s | 152 | 0 |
| Rattlevote decides, 75 s | 161 | 0 |
| Same, 165 s, `kill -9` on each validator in turn | 395 | 0. Each one voted again |
| Same, `kill -9` on all 4 at once | 34 before, 75 after | 0. Each one voted again |
| One validator without its journal | | It refuses to vote |

Each run was made once or twice: the 152 and the 161 do not say that one is faster than the other.

## What this does not show

- `kill -9` stops the program, not the machine: what the system had in memory still reaches the disk. No machine was unplugged.
- All 4 validators share one machine, with no real network delay, no attacker and almost no transactions.
- The link in `rattle.rs` is tested, not proved. The proofs stop at [`core/`](../core).
- A change of identity while running, a move from the old consensus, and snapshots were not tried.
- Agave also refuses to start, by default, when a validator that voted has lost its history. That lock was off in the last run, to try ours.

## Do it again

On x86-64 Linux, with what Agave needs to build, Rust 1.97.1 and about 30 GB of disk:

```bash
git clone --depth 1 --branch v4.3.2 https://github.com/anza-xyz/agave
python3 node/apply.py agave core
(cd agave && cargo +1.97.1 build --release -p agave-validator -p solana-genesis -p solana-keygen)
python3 node/net.py agave run-1 rattle 165 --kill
python3 node/net.py agave run-2 rattle 40 --worst
```

`RATTLEVOTE=<folder>` turns Rattlevote on and says where the journals go. `RATTLEVOTE_FIRST_START=1` lets a validator that never voted make its journal. Without a journal and without that word from a human, it refuses to vote.
