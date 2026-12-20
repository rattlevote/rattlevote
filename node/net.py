"""A private network of 4 real validators on this machine, with test money only.

  python3 net.py AGAVE FOLDER rattle|agave|watch SECONDS [--kill] [--worst] [--observer]

--kill: one validator after the other is stopped with kill -9, then started again.
--worst: all of them at once; then one loses its journal, and has to refuse to vote.
--observer: with watch. After a while a 5th node joins from a snapshot, without the right to vote; it
is stopped with kill -9, and joins again.
watch: Agave decides, Rattlevote looks on, and their votes are compared.
It ends with what the votes in the logs say: every vote is logged before it leaves.
"""
import json, os, random, re, resource, shutil, signal, subprocess, sys, time, urllib.request
from collections import defaultdict
from pathlib import Path

N = 4
agave, dir, mode, seconds = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3], int((sys.argv + [0])[4])
kills = "--kill" in sys.argv
bin = agave / "target/release"
node = lambda i: dir / f"node{i}"
PORTS = int(os.environ.get("PORTS", 8000))
procs = {}

def sh(*a, **k):
    return subprocess.run([str(x) for x in a], check=True, capture_output=True, text=True, **k).stdout.strip()

def pubkey(i, name="identity"):
    return sh(bin / "solana-keygen", "pubkey", node(i) / f"{name}.json")

def setup():
    assert not dir.exists(), f"{dir} is already there"
    dir.mkdir(parents=True)
    (dir / "journals").mkdir()
    args = []
    for i in range(N):
        node(i).mkdir()
        for name in ("identity", "vote", "stake"):
            sh(bin / "solana-keygen", "new", "--no-passphrase", "-so", node(i) / f"{name}.json")
        args += ["--bootstrap-validator", *(node(i) / f"{n}.json" for n in ("identity", "vote", "stake"))]
    for i in range(N):
        args += ["--bootstrap-validator-bls-pubkey", sh(bin / "solana-keygen", "bls_pubkey", node(i) / "identity.json")]
    sh(bin / "solana-keygen", "new", "--no-passphrase", "-so", dir / "faucet.json")
    up = "BPFLoaderUpgradeab1e11111111111111111111111"
    for address, name in (("AddressLookupTab1e1111111111111111111111111", "address_lookup_table-3.0.0"),
                          ("Config1111111111111111111111111111111111111", "config-3.0.0"),
                          ("Feature111111111111111111111111111111111111", "feature_gate-0.0.1"),
                          ("Stake11111111111111111111111111111111111111", "stake-5.1.0")):
        so = agave / f"program-binaries/src/programs/core_bpf_{name}.so"
        args += ["--upgradeable-program", address, up, so, "none"]
    sh(bin / "solana-genesis", *args, "--ledger", node(0) / "ledger",
       "--faucet-pubkey", dir / "faucet.json", "--faucet-lamports", 500000000000000000,
       "--bootstrap-validator-stake-lamports", 10_000_000_000_000,
       "--hashes-per-tick", "sleep", "--cluster-type", "development",
       "--max-genesis-archive-unpacked-size", 1073741824, cwd=agave)
    for i in range(1, N):
        shutil.copytree(node(0) / "ledger", node(i) / "ledger")

def start(i, first=False, alone=False, more=(), mode=None, journals=None):
    mode = mode or globals()["mode"]
    journals = journals or dir / "journals"
    env = dict(os.environ, RUST_LOG="solana=info,agave=info", RUST_BACKTRACE="1")
    for name in ("RATTLEVOTE", "RATTLEVOTE_WATCH"):
        env.pop(name, None)
    if mode == "watch":
        env["RATTLEVOTE_WATCH"] = str(journals)
    if mode == "rattle":
        env["RATTLEVOTE"] = str(journals)
        if first:
            (journals / f"{pubkey(i)}.first").touch()
    base = PORTS + 100 * i
    args = ["--ledger", node(i) / "ledger", "--identity", node(i) / "identity.json",
            "--vote-account", node(i) / "vote.json", "--gossip-port", base + 1,
            "--dynamic-port-range", f"{base + 10}-{base + 90}", "--rpc-port", PORTS + 899 + 10 * i,
            "--bind-address", "127.0.0.1", "--full-rpc-api", "--allow-private-addr", "--no-poh-speed-test",
            "--no-os-network-limits-test", "--no-wait-for-vote-to-start-leader", "--no-snapshot-fetch",
            "--no-genesis-fetch", "--no-incremental-snapshots", "--no-xdp", "--log", "-", *more]
    if not alone:
        args += ["--entrypoint", f"127.0.0.1:{PORTS + 1}" if i else f"127.0.0.1:{PORTS + 101}"]
    if "--observer" in sys.argv:
        if i < N:
            args += ["--full-snapshot-interval-slots", 100]
        else:
            args = [a for a in args if a not in ("--no-snapshot-fetch", "--no-genesis-fetch", node(i) / "vote.json", "--vote-account")]
            args += ["--no-voting"]
    log = open(node(i) / "log", "ab")
    procs[i] = subprocess.Popen([str(bin / "agave-validator"), *map(str, args)], env=env, stdout=log, stderr=log)

def slot(i, commitment="finalized"):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getSlot", "params": [{"commitment": commitment}]}).encode()
    q = urllib.request.Request(f"http://127.0.0.1:{PORTS + 899 + 10 * i}", body, {"Content-Type": "application/json"})
    try:
        return json.load(urllib.request.urlopen(q, timeout=2)).get("result")
    except Exception:
        return None

def wait_for_0():
    while slot(0, "processed") is None and procs[0].poll() is None:
        time.sleep(0.2)

def observer():
    if not node(N).exists():
        node(N).mkdir()
        sh(bin / "solana-keygen", "new", "--no-passphrase", "-so", node(N) / "identity.json")
    start(N)

def watched(i):
    """What Rattlevote said beside Agave, and whether it said the same."""
    text = re.sub(r"\x1b\[[0-9;]*m", "", (node(i) / "log").read_text(errors="replace"))
    lives = re.split(r"Rattlevote watches, ", text)[1:]
    good = bool(lives)
    for n, life in enumerate(lives):
        ours, bad = defaultdict(set), []
        for kind, s, rest in re.findall(r"Rattlevote would vote: (\w+)\(.*?slot: (\d+)(.*)", life):
            ours[int(s)].add((kind, rest))
        for s, v in ours.items():
            kinds = [k for k, _ in v]
            if kinds.count("Notarize") > 1 or {"Notarize", "Skip"} <= set(kinds) or \
               ("Finalize" in kinds and set(kinds) & {"Skip", "SkipFallback", "NotarizeFallback"}):
                bad.append(s)
        told = re.findall(r"Rattlevote watched (.*)", life)
        differ = life.count("Rattlevote DIFFERS") + life.count("stops watching")
        n_votes = sum(map(len, ours.values()))
        print(f"  node {i}, life {n + 1}, {life.split(',')[0]}: {n_votes} votes, slots {min(ours, default=None)} to "
              f"{max(ours, default=None)}, {differ} differences, contradictions: {bad or 0}; last word: {told[-1] if told else None}")
        good &= not differ and not bad and n_votes > 0
    return good

def votes(i):
    """(notarized, finalized, skipped, other) of one validator, from its log, all its lives together."""
    notar, final, skip, fall, total = defaultdict(set), set(), set(), set(), 0
    for line in open(node(i) / "log", errors="replace"):
        line = re.sub(r"\x1b\[[0-9;]*m", "", line)
        if "Rattlevote: " in line:
            v = line.split("Rattlevote: ", 1)[1]
            s = int(re.search(r"slot: (\d+)", v)[1])
            total += 1
            if v.startswith("NotarizeFallback"): fall.add(s)
            elif v.startswith("Notarize"): notar[s].add(re.search(r"block_id: (\w+)", v)[1])
            elif v.startswith("Finalize"): final.add(s)
            elif v.startswith("SkipFallback"): fall.add(s)
            elif v.startswith("Skip"): skip.add(s)
            else: raise SystemExit(f"a vote that I cannot read: {v}")
        elif m := re.search(r"Voting notarize for (\d+) (\w+)", line): notar[int(m[1])].add(m[2]); total += 1
        elif m := re.search(r"Voting finalize for (\d+)", line): final.add(int(m[1])); total += 1
        elif m := re.search(r"Voting skip for (\d+)", line): skip.add(int(m[1])); total += 1
        elif m := re.search(r"Voting notarize-fallback for .*slot: (\d+)", line): fall.add(int(m[1])); total += 1
        elif m := re.search(r"Voting skip-fallback for (\d+)", line): fall.add(int(m[1])); total += 1
    bad = [f"slot {s}: two blocks" for s, b in notar.items() if len(b) > 1]
    bad += [f"slot {s}: notarize and skip" for s in skip & set(notar)]
    bad += [f"slot {s}: finalize and skip or fallback" for s in final & (skip | fall)]
    return total, len(notar), len(final), len(skip), len(fall), bad

def main():
    resource.setrlimit(resource.RLIMIT_NOFILE, (1_000_000, 1_000_000))
    setup()
    ok = True
    try:
        for i in range(N):
            start(i, first=True, alone=i == 0)
            i or wait_for_0()
        began, next_kill, down, killed = time.time(), 45, None, 0
        rng = random.Random(7)
        last = stage = 0
        while time.time() - began < seconds:
            time.sleep(0.25)
            t = time.time() - began
            for i, p in procs.items():
                if p.poll() is not None and i != down:
                    print(f"{t:5.0f}s  node {i} stopped by itself, code {p.returncode}", flush=True); ok = False
            if not ok:
                break
            if kills and down is None and t > next_kill and t < seconds - 30:
                down = (killed + 1) % N
                time.sleep(rng.random())
                procs[down].send_signal(signal.SIGKILL); procs[down].wait(); killed += 1
                up_at = t + 4 + 4 * rng.random()
                print(f"{t:5.0f}s  kill -9 on node {down}", flush=True)
            elif down is not None and t > up_at:
                start(down); print(f"{t:5.0f}s  node {down} started again", flush=True)
                down, next_kill = None, t + 18
            if "--observer" in sys.argv:
                if stage == 0 and t > 60:
                    observer(); stage = 1; print(f"{t:5.0f}s  node {N} joins to look on", flush=True)
                elif stage == 1 and t > 60 + (seconds - 60) / 2:
                    procs[N].send_signal(signal.SIGKILL); procs[N].wait(); observer(); stage = 2
                    print(f"{t:5.0f}s  kill -9 on node {N}, and it joins again", flush=True)
            if t - last > 10:
                last = t
                print(f"{t:5.0f}s  final slots {[slot(i) for i in sorted(procs)]}", flush=True)
        if "--worst" in sys.argv and ok:
            before = slot(0)
            for p in procs.values(): p.send_signal(signal.SIGKILL)
            for p in procs.values(): p.wait()
            print("kill -9 on all 4, final slot was", before, flush=True)
            for i in range(N):
                start(i, alone=i == 0)
                i or wait_for_0()
            limit = time.time() + 100
            while (slot(0) or 0) < before + 30 and time.time() < limit: time.sleep(0.5)
            print("started again, final slots", [slot(i) for i in range(N)], flush=True)
            ok &= (slot(0) or 0) >= before + 30
            procs[3].send_signal(signal.SIGKILL); procs[3].wait()
            me = sh(bin / "solana-keygen", "pubkey", node(3) / "identity.json")
            (dir / "journals" / f"{me}.journal").rename(dir / "lost.journal")
            size = (node(3) / "log").stat().st_size
            # Agave has its own lock at the start: off, so that ours is the one tried.
            start(3, more=["--do-not-require-vote-history"])
            try: procs[3].wait(40)
            except subprocess.TimeoutExpired: pass
            new = (node(3) / "log").read_bytes()[size:].decode(errors="replace")
            voted = "Rattlevote: " in new or "Voting " in new
            silent = not voted and "not voting" in new
            print("without its journal, node 3:", "refuses to vote" if silent else "VOTED" if voted else "stopped for another reason", "- process", procs[3].poll(), flush=True)
            ok &= silent
        end = [slot(i) for i in range(N)]
        print("final slots at the end", end, "kills", killed)
    finally:
        for p in procs.values():
            p.poll() is None and p.terminate()
        for p in procs.values():
            try: p.wait(20)
            except subprocess.TimeoutExpired: p.kill()
    for i in range(N):
        total, *kinds, bad = votes(i)
        print(f"node {i}: {total} votes (notarize, finalize, skip, fallback: {kinds}), contradictions: {bad or 0}")
        ok &= not bad and total > 0
        lives = re.split(r"Rattlevote decides", (node(i) / "log").read_text(errors="replace"))[1:]
        for n, life in enumerate(lives[1:], 1):
            seen = [int(s) for s in re.findall(r"Rattlevote: .*slot: (\d+)", life)]
            print(f"    start {n}: {len(seen)} votes, slots {min(seen, default=None)} to {max(seen, default=None)}")
            ok &= len(seen) > 0
    if mode == "watch":
        for i in sorted(procs):
            ok &= watched(i)
    for f in sorted((dir / "journals").iterdir()):
        print(f.name[:8], f.stat().st_size, "bytes")
    print("OK" if ok else "FAILED")
    sys.exit(not ok)

if __name__ == "__main__":
    main()
