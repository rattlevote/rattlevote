![Rattlevote: built to never vote against itself](docs/banner.png)

# Rattlevote

A Solana voting core built to never vote against itself.

Rattlevote covers the decisions of Votor, the voting part of Solana's Alpenglow consensus: an event goes in, votes come out. Its rules are written in [AnTT](https://github.com/anthropics/rattle), the proof language of the Rattle project, and proved never to contradict themselves, even when the power fails. A Rust program follows those rules and keeps its votes in a crash-safe journal.

**This is research code. It is not a validator, it has not been audited, and it must not run on mainnet.**

## What is proved

For any sequence of events and restarts:

1. Two `notarize` votes in one slot are always for the same block.
2. No slot gets both a `notarize` and a `skip` vote.
3. A slot with a `finalize` vote has no `skip` and no fallback vote, before or after it.

The same three promises hold through crashes, power cuts and lost records, as long as:

- each record is written whole or not at all;
- the disk tells the truth when it reports a sync;
- a synced record stays readable, or is known to be lost;
- an operator who restarts a validator without its record picks a slot later than every slot it voted in.

The statements are in [`specs/Guard.antt`](specs/Guard.antt) and [`specs/Crash.antt`](specs/Crash.antt), the proofs in [`proofs/`](proofs).

## What is tested, not proved

Rattle compiles the program in [`core/`](core) unchanged and proves that it is memory safe: no undefined behavior, for any input. That relies on the parts that [Rattle asks you to trust](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md), and on a prebuilt compiler whose hash several people reproduced, but which we have not built ourselves yet.

**The program is not proved to match the rules.** That is the next step. So far:

| Test | Result |
|---|---|
| Against the real `agave-votor` 4.3.2 | 134,400 random scenarios, over 2 million votes, 0 differences |
| Against a transcription of the specification | 100,000 random scenarios, 0 differences |
| Simulated power cuts | About 770, no contradictory vote |

Known limits:

- The power cuts are simulated. No machine was unplugged.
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

The comparison with Agave is explained in [`compare/README.md`](compare/README.md).

## What is where

| Path | Contents |
|---|---|
| [`RULES.md`](RULES.md) | Each rule, its source in Agave and in the white paper, and where the two differ |
| [`specs/`](specs) | The rules and the theorem statements, in AnTT |
| [`proofs/`](proofs) | The proofs, in AnTT |
| [`core/`](core) | The voter and its journal, in Rust, with no dependencies |
| [`compare/`](compare) | The comparison with Agave: method, results, timings |

## License and credits

Apache 2.0, see [`LICENSE`](LICENSE). The rules are derived from [`agave-votor`](https://crates.io/crates/agave-votor) 4.3.2 (Apache 2.0) and the Alpenglow white paper v1.1.

Rattlevote is an independent project. It is not affiliated with or endorsed by Anthropic, Anza or the Solana Foundation.
