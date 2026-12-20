# Comparison with the real Agave

The votes were compared with `agave-votor` 4.3.2 on 19 December 2026, then with 4.5.1 on 20 December. The times were measured with 4.3.2, on a MacBook (Apple M3 Pro) and on a rented Linux server (8 virtual cores of an AMD EPYC Milan, virtual disk).

## Same votes?

[diff.rs](diff.rs) sends the same events to Agave's real `handle_event` and to our program, then compares the votes one by one.

With 4.5.1, on the Mac, with seeds never used before:

| | Without a moving root | With a moving root |
|---|---|---|
| Scenarios | 40,000 | 2,000 |
| Events | 1,687,138 | 94,799 |
| Votes | 698,528 | 39,683 |
| Restarts | 83,522 | 4,319 |
| Differences | **0** | **0** |

A rule broken on purpose in a copy of our program was caught. From 4.3.2 to 4.5.1 the voting rules did not change, as far as we could read; the test had to follow a few types that did.

With 4.3.2:

| | Without a moving root | With a moving root |
|---|---|---|
| Scenarios | 112,000 | 5,600 |
| Differences | **0** | **0** |

In all: 117,600 scenarios, 4,992,779 events, 2,073,697 votes, 245,126 restarts, 13,931 root moves. That was on the Mac. The server ran 16,800 other scenarios with the proved voter (712,768 events), then 12,800 others with the proved voter and journal (544,427 events), also with 0 differences. A failure prints its seed, so that it can be replayed. Two rules broken on purpose in our program were caught.

Good to know:

- Agave works out by itself when the root moves and when a missing parent becomes ready. Our program gets both facts from outside: the test reads them from Agave and passes them on.
- The restarts are clean: this compares how votes are read back, not power cuts.
- The events are random, over 14 slots, and not taken from the real network.

## Cost of a vote written to disk

Median time, three runs of 60 measurements. "Waiting" means: not sending the vote before the disk confirms.

On the Linux server:

| Slots not settled yet | Agave, not waiting (the real Agave) | Ours, not waiting | Agave, if it were made to wait | Ours, waiting (our choice) | Bytes, Agave | Bytes, ours |
|---|---|---|---|---|---|---|
| 4 | 84 to 89 µs | 3 µs | 395 to 420 µs | 301 to 309 µs | 579 | 53 |
| 32 | 88 to 96 µs | 3 µs | 401 to 420 µs | 296 to 315 µs | 2,175 | 53 |
| 256 | 143 to 145 µs | 3 µs | 471 to 489 µs | 312 µs | 14,943 | 53 |
| 2,000 | 528 to 529 µs | 3 µs | 899 to 917 µs | 297 to 308 µs | 114,351 | 53 |

On the Mac:

| Slots not settled yet | Agave, not waiting (the real Agave) | Ours, not waiting | Agave, if it were made to wait | Ours, waiting (our choice) | Bytes, Agave | Bytes, ours |
|---|---|---|---|---|---|---|
| 4 | 172 to 203 µs | 4 to 5 µs | 3.1 to 4.0 ms | 2.6 to 3.0 ms | 579 | 53 |
| 32 | 209 to 327 µs | 2 to 6 µs | 4.0 ms | 2.5 to 3.0 ms | 2,175 | 53 |
| 256 | 277 to 486 µs | 3 to 6 µs | 4.0 ms | 1.7 to 3.0 ms | 14,943 | 53 |
| 2,000 | 717 to 863 µs | 3 to 5 µs | 3.9 to 4.9 ms | 2.9 to 3.0 ms | 114,351 | 53 |

Agave rewrites and signs its whole history at each vote. We add 53 bytes for a `notarize`, and rewrite the file when it goes past 1 MB.

**To be fair:**

- For the same work, we write much less, and faster.
- **But in normal conditions our careful version is slower than the real Agave**, because it waits for the disk: about 0.3 ms against 0.09 ms on the server, and 3 ms against 0.2 ms on the Mac. With 2,000 slots not settled, it is faster on the server even so. That is the price of safety after a power cut. A slot lasts 400 ms.
- The server's disk is virtual. When it says that a write is done, we take the host's word for it.
- Agave signs its file with the validator's key. Our journal has only a checksum: it sees accidents, not a deliberate change. Part of our lead comes from that.

## Deciding

Keeping track of a slot with no trouble (200,000 slots, root 32 slots behind): about 0.8 µs for Agave's `VoteHistory`, 0.1 µs for our program. That is eight times less, but **it will not show in practice**: network, signatures and disk cost far more.

## Repeating the comparison

`sh compare/prepare.sh <folder>` prepares the copy of Agave; the command to run is at the top of that script. `RUNS`, `ROOT_RUNS` and `FROM` set the number of scenarios and the first seed. The measurements are the `cost_of_…` tests, to be run with `--ignored` and with debug checks off (`CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=false CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=false`).

A Mac also needs `LIBCLANG_PATH=/Library/Developer/CommandLineTools/usr/lib` and `DYLD_FALLBACK_LIBRARY_PATH=/Library/Developer/CommandLineTools/usr/lib:/usr/lib`.
