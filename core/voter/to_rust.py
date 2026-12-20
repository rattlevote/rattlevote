#!/usr/bin/env python3
"""Writes src/voter.rs, src/keeper.rs and src/link.rs, for cargo, from the proved voter/src/lib.rt,
keeper/src/lib.rt and link/src/lib.rt. With --check, only compares them.

The code is the same, line for line. Only what cargo can't read goes: contracts, ghost fields, and
attributes of Rattle. Derives that tests use are added."""

import re
import sys
from pathlib import Path

here = Path(__file__).parent
DERIVES = {
    "#[derive(Clone, Copy)]": "#[derive(Clone, Copy, PartialEq, Eq, Debug)]",
    "#[derive(Drop)]": "#[derive(Clone)]",
}
VOTER = """//! What to vote for: events in, votes out. No clock, no network, no disk. The tags [R..] are those
//! of RULES.md.
//!
//! Made by voter/to_rust.py from voter/src/lib.rt, where this code is proved. Change it there.

"""
KEEPER = """//! The journal, byte by byte, and the voter that waits for it: votes come out of `commit` alone, once
//! the disk holds them.
//!
//! Made by voter/to_rust.py from keeper/src/lib.rt, where this code is proved. Change it there.

"""
LINK = """//! What the program around the voter may do with its answers: what to do at the start, which votes may
//! be signed, and whether two answers are the same.
//!
//! Made by voter/to_rust.py from link/src/lib.rt, where this code is proved. Change it there.

"""


def rust(text, header):
    text = text.replace("use voter::", "use crate::voter::").replace("use keeper::", "use crate::keeper::").replace(": Disk + Drop>", ": Disk>")
    out, depth = [], 0
    for line in text.split("\n"):
        if depth == 0 and re.match(r"\s*(requires|ensures|ghost) ?\b.*\{", line):
            if line.strip().startswith("ghost"):
                while out and out[-1].strip().startswith("///"):
                    out.pop()
            depth = line.count("{") - line.count("}")
            if depth == 0 and line.endswith("};") and not line.strip().startswith("ghost"):
                out[-1] += ";"
            continue
        if depth > 0:
            depth += line.count("{") - line.count("}")
            if depth == 0 and line.endswith("};"):
                out[-1] += ";"
            continue
        if line.startswith("#!["):
            continue
        out.append(DERIVES.get(line, line))
    return header + "\n".join(out).strip() + "\n"


for name, header in [("voter", VOTER), ("keeper", KEEPER), ("link", LINK)]:
    made = rust((here.parent / name / "src/lib.rt").read_text(), header)
    made = re.sub(r"(fn [^\n]*[^{;\n])\n\s*\{\n", r"\1 {\n", made)
    target = here.parent / f"src/{name}.rs"
    if "--check" not in sys.argv:
        target.write_text(made)
    elif target.read_text() != made:
        sys.exit(f"src/{name}.rs differs from {name}/src/lib.rt")
