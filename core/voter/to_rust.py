#!/usr/bin/env python3
"""Writes ../src/voter.rs, for cargo, from the proved src/lib.rt. With --check, only compares them.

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
HEADER = """//! What to vote for: events in, votes out. No clock, no network, no disk. The tags [R..] are those
//! of RULES.md.
//!
//! Made by voter/to_rust.py from voter/src/lib.rt, where this code is proved. Change it there.

"""


def rust(text):
    out, depth = [], 0
    for line in text.split("\n"):
        if depth == 0 and re.match(r"\s*(requires|ensures|ghost) ?\b.*\{", line):
            if line.strip().startswith("ghost"):
                while out and out[-1].strip().startswith("///"):
                    out.pop()
            depth = line.count("{") - line.count("}")
            continue
        if depth > 0:
            depth += line.count("{") - line.count("}")
            continue
        if line.startswith("#!["):
            continue
        out.append(DERIVES.get(line, line))
    return HEADER + "\n".join(out).strip() + "\n"


made = rust((here / "src/lib.rt").read_text())
made = re.sub(r"(fn [^\n]*[^{;\n])\n\s*\{\n", r"\1 {\n", made)
target = here.parent / "src/voter.rs"
if "--check" in sys.argv:
    sys.exit(0 if target.read_text() == made else "src/voter.rs differs from voter/src/lib.rt")
target.write_text(made)
