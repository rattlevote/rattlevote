![Rattlevote: built to never vote against itself](docs/banner.png)

# Rattlevote

A Solana voting core built to never vote against itself.

Rattlevote covers the decisions of Votor, the voting part of Solana's Alpenglow consensus: an event goes in, votes come out. Its rules are written in [AnTT](https://github.com/anthropics/rattle), the proof language of the Rattle project, and proved never to contradict themselves, even when the power fails. A program proved to follow those rules keeps its votes in a journal, and is proved never to send two votes that contradict each other, through stops at any byte of a write.

**This is research code. It is not a validator, it has not been audited, and it must not run on mainnet.**

## What is proved

For any sequence of events and restarts:

1. Two `notarize` votes in one slot are always for the same block.
2. No slot gets both a `notarize` and a `skip` vote.
3. A slot with a `finalize` vote has no `skip` and no fallback vote, before or after it.

The same three promises hold through crashes, power cuts and lost records, as long as:

- each record is written whole or not at all (for the program, this one is proved from weaker assumptions, below);
- the disk tells the truth when it reports a sync;
- a synced record stays readable, or is known to be lost;
- an operator who restarts a validator without its record picks a slot later than every slot it voted in.

The statements are in [`specs/Guard.antt`](specs/Guard.antt) and [`specs/Crash.antt`](specs/Crash.antt), the proofs in [`proofs/`](proofs).

**The voter follows its rules.** The program that turns events into votes is proved to send, for any genesis block and any sequence of events it listens to, the votes of the specification: same votes, and in the same order as long as no old votes are asked for again. It is also proved never to panic, never to overflow and always to finish. The code and its contracts are in [`core/voter/src/lib.rt`](core/voter/src/lib.rt) (see `replay` and `handle`), the mathematical side in [`proofs/Theorem.antt`](proofs/Theorem.antt).

What that statement leaves out:

- Events about slots that are settled, or 100,000 slots or more past the root, are ignored. The comparison is with the specification given the other events. To ignore an event is always safe.
- [`core/src/voter.rs`](core/src/voter.rs), [`core/src/keeper.rs`](core/src/keeper.rs) and [`core/src/link.rs`](core/src/link.rs), which cargo compiles, are made from the proved files by [`core/voter/to_rust.py`](core/voter/to_rust.py), which removes the contracts. That script and `rustc` are not part of the proof.

**The journal keeps the promises.** The program that writes the file, waits for the disk, and reads the file back is in [`core/keeper/src/lib.rt`](core/keeper/src/lib.rt). What is proved of it:

- No vote comes out before the disk said that it holds the record of it (`commit`).
- Reading the file gives back the memory that was written, byte for byte (`history`, `open`). If the program stopped in the middle of a write, at any byte, the unfinished record is dropped and nothing else. This does not count on the checksum.
- So, for any sequence of events, commits, stops, restarts and lost files, the votes that came out never break the three promises (`no-vote-against-itself`, in [`core/keeper/proofs/Run.antt`](core/keeper/proofs/Run.antt)).

What it takes for granted, and no program can prove:

- The disk does what `trait Disk` says: once it answers yes, the file is what was asked for, and stays readable.
- A stop leaves all that was confirmed, then a beginning of the record that was being added. A disk that leaves other bytes there is only caught by the checksum, which is very likely but not proved.
- A file that replaces the old one does so at once.
- Whoever restarts a validator without its file picks a slot later than every slot it voted in.

What it does not say: that a good file is always accepted. A refusal means silence, which is safe. The tests cover it.

**Only saved votes may be signed, and only by a program that decides.** Between the journal and a validator there is one more piece, [`core/link/src/lib.rt`](core/link/src/lib.rt). What is proved of it:

- The votes that it gives to be signed are those of the specification for this event, and the disk holds them (`answer`).
- A program that only looks on gives nothing to sign, whatever it hears (`signed`).
- It never votes without a journal, unless a human said that this validator never voted; it never makes a first journal where there is one; and it refuses to decide and look on at once (`start`).
- When it says that two lists of votes are the same, they are (`same_votes`).

What is left around it, in [`node/`](node), is tested and not proved: turning Agave's events and votes into ours and back, and being called at the right places in Agave.

## What is tested, not proved

**The few lines that call the operating system** ([`core/src/disk.rs`](core/src/disk.rs) and [`core/src/guarded.rs`](core/src/guarded.rs)): that they do what `trait Disk` asks for. Rattle compiles the whole of [`core/`](core) and proves that it is memory safe: no undefined behavior, for any input. All of this relies on the parts that [Rattle asks you to trust](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md), and on a prebuilt compiler whose hash several people reproduced, but which we have not built ourselves yet.

| Test | Result |
|---|---|
| Against the real `agave-votor` 4.5.1 | 42,000 random scenarios, 738,211 votes, 0 differences (and 164,000 scenarios against 4.3.2) |
| Faults planted on purpose | 28 in the proved program, all refused by the proof: 8 in the voter, 8 in the journal, 12 in the link |
| Against a transcription of the specification | 100,000 random scenarios, 0 differences |
| Simulated power cuts | About 770, no contradictory vote |

On a private network of 4 real validators (Agave 4.5.1 with Rattlevote taking every voting decision), the chain went on through `kill -9` on each of them, then on all 4 at once, with no contradictory vote. Neither was there one when the identity moved to another machine and back, when the disk was full, when the journal was damaged, old or lost, or when a validator went from Agave to Rattlevote and back. How, and what it does not show: [`node/README.md`](node/README.md).

Known limits:

- The power cuts are simulated. No machine was unplugged.
- After a restart, the program can know a little more than the rules ask for: it also writes the file when old votes are sent again and something new was learned. Never less.
- If the disk spoils the very last record after a good sync, the program takes it for a power cut and can forget that vote.
- Waiting for the disk has a price: about 0.3 ms per vote on a Linux server, against about 0.09 ms for Agave, which chooses not to wait.

## Check it yourself

The proofs. You need [rustup](https://rustup.rs) and a C compiler; building AnTT takes about 15 minutes and 9 GiB of memory.

```bash
git clone https://github.com/rattlevote/rattlevote
git clone https://github.com/anthropics/rattle
git -C rattle checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
(cd rattle/antt && cargo build --release -p antt)
cd rattlevote
../rattle/antt/target/release/antt check --no-cache proofs
```

It should end with no declaration refused and none with holes. The check trusts AnTT's native arithmetic on natural numbers.

The program, with Rust 1.97.1:

```bash
cd core && cargo test --release
```

The program, with Rattle, on x86-64 Linux with `rattle` beside this repository and [its compiler built](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle#getting-started). This proves that it is memory safe, then runs it on random histories and power cuts:

```bash
cd core && bazel run //tests/common:check -- 20000 100
```

The proofs of the voter, of its journal and of the link, on the same machine:

```bash
cd core && bazel build //voter:voter //keeper:keeper //link:link && python3 voter/to_rust.py --check
```

The comparison with Agave is explained in [`compare/README.md`](compare/README.md).

## What is where

| Path | Contents |
|---|---|
| [`RULES.md`](RULES.md) | Each rule, its source in Agave and in the white paper, and where the two differ |
| [`specs/`](specs) | The rules and the theorem statements, in AnTT |
| [`proofs/`](proofs) | The proofs, in AnTT |
| [`core/`](core) | The voter and its journal, in Rust, with no dependencies |
| [`core/voter/`](core/voter) | The voter with its contracts, and the proof that it follows the rules |
| [`core/keeper/`](core/keeper) | The journal with its contracts, and the proof that votes wait for the disk |
| [`core/link/`](core/link) | What may be done with the votes, with its contracts and proofs |
| [`node/`](node) | Rattlevote inside a copy of Agave, on a private network |
| [`compare/`](compare) | The comparison with Agave: method, results, timings |

## License and credits

Apache 2.0, see [`LICENSE`](LICENSE). The rules are derived from [`agave-votor`](https://crates.io/crates/agave-votor) 4.3.2 (Apache 2.0), whose voting rules are the same in 4.5.1, and the Alpenglow white paper v1.1.

Rattlevote is an independent project. It is not affiliated with or endorsed by Anthropic, Anza or the Solana Foundation.
