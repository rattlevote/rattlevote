"""The moments when a validator could forget that it voted, on private networks with test money only.

  PORTS=20000 python3 cases.py AGAVE FOLDER swap|disk|adopt|ledger

swap: the identity goes to a second machine and back, with and without its journal.
disk: no room left for the journal, a damaged journal, another's journal, two programs for one journal.
adopt: from Agave to Rattlevote, back to Agave, to Rattlevote again; then a journal that is lost.
ledger: a validator loses its whole ledger, but not its journal.

After each step, what a validator may do is compared with what it does: the chain itself says whether
it votes. At the end, all the votes of one identity, on all machines, are put together.
"""
import json, os, re, resource, shutil, signal, subprocess, sys, time, urllib.request
from collections import defaultdict
import net
from net import dir, node, procs, pubkey, sh, slot, start

case, failed, began = sys.argv[3], [], time.time()
net.mode = "rattle"

def check(what, good):
    print(f"{time.time() - began:5.0f}s  {'ok    ' if good else 'FAILED'}  {what}", flush=True)
    good or failed.append(what)

def last_vote(i=3):
    """What the chain, seen by validator 0, last heard of the vote account of validator i."""
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "getVoteAccounts", "params": [{"commitment": "processed"}]}).encode()
    q = urllib.request.Request(f"http://127.0.0.1:{net.PORTS + 899}", body, {"Content-Type": "application/json"})
    me = pubkey(i, "vote")
    try: r = json.load(urllib.request.urlopen(q, timeout=2))["result"]
    except Exception: return 0
    return next((v["lastVote"] for v in r["current"] + r["delinquent"] if v["votePubkey"] == me), 0)

def votes_again(within=60):
    """Two votes that are new, seen by the chain."""
    first, limit = last_vote(), time.time() + within
    while time.time() < limit:
        if last_vote() > first + 8: return True
        time.sleep(0.5)
    return False

def silent(seconds=8):
    time.sleep(3)  # what was on its way
    before, slot0 = last_vote(), slot(0)
    time.sleep(seconds)
    return last_vote() == before and slot(0) > slot0 + 8

def log(i):
    f = node(i) / "log"
    return re.sub(r"\x1b\[[0-9;]*m", "", f.read_text(errors="replace")) if f.exists() else ""

def refuses(i, why, within=40, **how):
    """It stops by itself, says why, and cast no vote."""
    old = len(log(i))
    start(i, mode="rattle", **how)
    try: procs[i].wait(within)
    except subprocess.TimeoutExpired: return False
    new = log(i)[old:]
    return why in new and "Rattlevote: " not in new and "Voting " not in new

def stop(i, how=signal.SIGKILL): procs[i].send_signal(how); procs[i].wait(30)

def be(i, key, *more):
    """Changes the identity of a running validator. None if it did, else what it answered."""
    r = subprocess.run([str(x) for x in (net.bin / "agave-validator", "--ledger", node(i) / "ledger", "set-identity", *more, key)],
                       capture_output=True, text=True)
    return None if r.returncode == 0 else r.stdout + r.stderr

def wait_for(s, i=0, within=60):
    limit = time.time() + within
    while (slot(i) or 0) < s and time.time() < limit: time.sleep(0.3)
    return (slot(i) or 0) >= s

def begin(**how):
    for i in range(4):
        start(i, first=how.get("mode") != "agave", alone=i == 0, **how)
        i or net.wait_for_0()

def swap():
    a, spare, there = node(3) / "identity.json", node(3) / "spare.json", dir / "journals4"
    there.mkdir()
    node(4).mkdir()
    shutil.copytree(node(3) / "ledger", node(4) / "ledger")
    for key in (spare, node(4) / "identity.json"):
        sh(net.bin / "solana-keygen", "new", "--no-passphrase", "-so", key)
    shutil.copy(node(3) / "vote.json", node(4) / "vote.json")
    journal = f"{pubkey(3)}.journal"
    begin()
    start(4, first=True, journals=there, more=["--authorized-voter", a])
    check("the network votes, and so does validator 3", wait_for(20) and votes_again())
    no = be(3, spare)
    check("an identity without a journal is refused, and it votes on", no and "no journal" in no and votes_again())
    (dir / "journals" / f"{pubkey(3, 'spare')}.first").touch()
    check("with the word of a human, it takes the spare identity", be(3, spare) is None)
    check("  and no longer votes", silent())
    check("  the word is used up", not (dir / "journals" / f"{pubkey(3, 'spare')}.first").exists())
    check("machine 2 caught up", wait_for(slot(0), 4))
    no = be(4, a)
    check("machine 2 cannot take the identity without the journal", no and "no journal" in no)
    no = be(4, a, "--do-not-require-vote-history")
    check("  nor when Agave's own lock is off", no and "no journal" in no)
    (there / f"{pubkey(3)}.first").touch()
    no = be(4, a, "--do-not-require-vote-history")
    check("  nor when a human wrongly says that it never voted", no and "the chain holds a vote" in no and silent(4))
    (there / f"{pubkey(3)}.first").unlink()
    shutil.copy(dir / "journals" / journal, there / journal)
    no = be(4, a)
    check(f"with the journal, machine 2 takes the identity {no or ''}", no is None and votes_again())
    check("machine 2 gives it back", be(4, node(4) / "identity.json") is None and silent(4))
    no = be(3, a)
    check("machine 1 has an old journal: refused", no and "the chain holds a vote" in no and silent(4))
    shutil.copy(there / journal, dir / "journals" / journal)
    no = be(3, a)
    check(f"with the latest one, it votes again {no or ''}", no is None and votes_again())
    no = be(4, a)
    check("machine 2 cannot vote at the same time with its old copy", no and "the chain holds a vote" in no)
    stop(3); start(3)
    check("after kill -9, machine 1 votes again", votes_again())
    stop(3)
    shutil.copy(dir / "journals" / journal, there / journal)
    check("machine 1 is down, and machine 2 goes on with the latest journal", be(4, a) is None and votes_again())
    time.sleep(5)
    be(4, node(4) / "identity.json")
    start(3)
    try: procs[3].wait(45)
    except subprocess.TimeoutExpired: pass
    life = log(3).split("Rattlevote decides")[-1]
    check("machine 1 starts again with its old journal: it casts no vote", "Rattlevote: " not in life)
    # Agave does not take back blocks made elsewhere under its own identity: then it cannot catch up.
    check("  it saw the votes of machine 2 and stopped, or it still waits to catch up",
          "the chain holds a vote" in life if procs[3].poll() is not None else "waits to catch up" in life)
    print("        ", "stopped" if procs[3].poll() is not None else "waits")

def disk():
    small = dir / "small"
    small.mkdir()
    sh("mount", "-t", "tmpfs", "-o", "size=256k", "tmpfs", small)
    journal = small / f"{pubkey(3)}.journal"
    node(4).mkdir()
    for name in ("ledger", "identity.json", "vote.json"):  # the same validator, a second time
        (shutil.copytree if name == "ledger" else shutil.copy)(node(3) / name, node(4) / name)
    for i in range(3):
        start(i, first=True, alone=i == 0)
        i or net.wait_for_0()
    start(3, first=True, journals=small)
    check("the network votes, and so does validator 3", wait_for(20) and votes_again())
    with open(small / "fill", "wb", 0) as f:
        try:
            while f.write(b"x" * 4096): pass
        except OSError: pass
    try: procs[3].wait(60)
    except subprocess.TimeoutExpired: pass
    check("no room left: it stops by itself", procs[3].poll() is not None and "No space left" in log(3))
    check("  no vote left without its record, and the others go on", silent())
    check("  still no room: it does not vote", refuses(3, "No space left", journals=small) or silent())
    if procs[3].poll() is None: stop(3)
    (small / "fill").unlink()
    start(3, journals=small)
    check("with room again, it votes again", votes_again())
    check("a second program with the same journal is refused", refuses(4, "another program has this journal", journals=small))
    check("  and the one that has it votes on", votes_again())
    stop(3)
    good = journal.read_bytes()
    bad = bytearray(good); bad[len(bad) // 2] ^= 4
    journal.write_bytes(bad)
    check("one damaged bit in an old record: refused", refuses(3, "the journal is damaged", journals=small))
    other = next(p for p in (dir / "journals").glob("*.journal"))
    journal.write_bytes(other.read_bytes())
    check("the journal of another validator: refused", refuses(3, "the journal of another validator", journals=small))
    journal.write_bytes(good)
    start(3, journals=small)
    check("with its own again, it votes again", votes_again())

def adopt():
    journals = dir / "journals"
    journal, first = journals / f"{pubkey(3)}.journal", journals / f"{pubkey(3)}.first"
    begin(mode="agave")
    check("the network votes with Agave alone", wait_for(30) and votes_again())
    stop(3)
    check("validator 3 goes to Rattlevote without a word: refused", refuses(3, "no journal"))
    first.touch()
    start(3, mode="rattle")
    check("with the word of a human, it is silent at first", silent())
    said = re.search(r"silent before slot (\d+)", log(3))
    check("  it says up to when", said)
    check("  then it votes", wait_for(int(said[1]), within=110) and votes_again())
    stop(3); start(3, mode="agave")
    check("back to Agave alone, it votes at once: Agave's file was up to date", votes_again())
    stop(3)
    check("to Rattlevote again with the old journal: refused", refuses(3, "the journal is too old"))
    journal.rename(dir / "old.journal")
    first.write_text("30\n")
    check("no journal, and a human gives a slot that is too early: refused", refuses(3, "not a slot later"))
    begin_at = slot(0) + 60
    first.write_text(f"{begin_at}\n")
    start(3, mode="rattle")
    check("with a later slot, it votes", wait_for(begin_at) and votes_again())
    seen = [int(s) for s in re.findall(r"Rattlevote: .*slot: (\d+)", log(3).split("Rattlevote decides")[-1])]
    check(f"  from that slot on: {min(seen)}, asked for {begin_at}", min(seen) >= begin_at)

def ledger():
    for i in range(4):
        start(i, first=True, alone=i == 0, more=["--full-snapshot-interval-slots", 50])
        i or net.wait_for_0()
    check("the network votes, and so does validator 3", wait_for(120) and votes_again())
    stop(3)
    shutil.rmtree(node(3) / "ledger")
    time.sleep(10)
    args = net.subprocess.Popen
    net.subprocess.Popen = lambda a, **k: args([x for x in a if x not in ("--no-snapshot-fetch", "--no-genesis-fetch")], **k)
    start(3)
    net.subprocess.Popen = args
    check("without its ledger, it takes a snapshot from the others and votes again", votes_again(90))

def together():
    """Every vote of one identity, on all machines."""
    told = defaultdict(lambda: defaultdict(set))
    for i in range(5):
        if not (node(i) / "log").exists(): continue
        for line in log(i).splitlines():
            if m := re.search(r"(\w{32,44}): Rattlevote: (\w+)\(.*?slot: (\d+)(?:.*?block_id: (\w+))?", line): me, kind, s, b = m.groups()
            elif m := re.search(r"(\w{32,44}): Voting (notarize|finalize|skip) for (\d+)(?: (\w+))?", line): me, kind, s, b = m.groups()
            elif m := re.search(r"(\w{32,44}): Voting (notarize|skip)-fallback for .*?(\d+)", line): me, kind, s, b = m[1], m[2] + "Fallback", m[3], None
            else: continue
            told[me][int(s)].add((kind.lower(), b))
    for me, slots in told.items():
        bad = []
        for s, v in slots.items():
            kinds = [k for k, _ in v]
            if kinds.count("notarize") > 1 or {"notarize", "skip"} <= set(kinds) or \
               ("finalize" in kinds and set(kinds) & {"skip", "skipfallback", "notarizefallback"}): bad.append(s)
        name = next((f"validator {i}" for i in range(4) if pubkey(i) == me), me[:8])
        check(f"{name}: {sum(map(len, slots.values()))} votes, contradictions: {bad or 0}", not bad)
    check("the votes of the 4 validators were found", len(told) >= 4)

resource.setrlimit(resource.RLIMIT_NOFILE, (1_000_000, 1_000_000))
net.setup()
try:
    {"swap": swap, "disk": disk, "adopt": adopt, "ledger": ledger}[case]()
    for i in range(3): check(f"validator {i} never stopped", procs[i].poll() is None)
finally:
    for p in procs.values(): p.poll() is None and p.kill()
    for p in procs.values(): p.wait()
    case == "disk" and subprocess.run(["umount", dir / "small"])
together()
print("OK" if not failed else f"FAILED: {failed}")
sys.exit(bool(failed))
