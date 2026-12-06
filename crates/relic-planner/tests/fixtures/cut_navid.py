"""Cut the parity fixtures for Navid's relics.py (the default chance ranking and trace plan).

Inputs (never committed): `navid_dump.json`, Navid's needed part paths on the DB copy (written by
a read-only run of his tennoscope.analyze_sets, see STATUS.md), and his `relics-verbose.txt` on
the same copy. Output: navid-needs.json and expected-navid.json here.

    python3 -I cut_navid.py NAVID_DUMP_JSON RELICS_VERBOSE_TXT OUT_DIR

Only needed paths that some relic in relics.json drops are kept: nothing else can match a reward.
The catalog's vaulted flags, which relics.py reads, are kept where they differ from relics.json.
"""
import json
import os
import re
import sys

dump_path, verbose_path, out = sys.argv[1:4]
dump = json.load(open(dump_path))
table = json.load(open(os.path.join(out, "relics.json")))
rewards = {w["path"] for r in table for w in r["rewards"]}

lines = open(verbose_path).read().splitlines()
header = lines[0]
cols = [header.index(c) for c in ("Relic", "Owned", "Vaulted", "Chance", "Refine?", "Needed parts")]


def field(line, i):
    end = cols[i + 1] if i + 1 < len(cols) else len(line)
    return line[cols[i]:end].strip()


def part(text):
    """'Khora Prime Systems 25% (V)' -> [25.0, True]: the chance and the (V) mark."""
    m = re.fullmatch(r".* (\d+)%( \(V\))?", text)
    return [float(m[1]), bool(m[2])]


rows = []
for line in lines[1:]:
    if line.endswith("useful relics."):
        break
    if line.startswith(" "):
        if line.strip():
            rows[-1]["parts"].append(part(line[cols[5]:].strip()))
        continue
    if not line:
        continue
    name = field(line, 0)
    count, refinement = field(line, 1).split("x ")
    chance = [float(c.rstrip("%")) for c in field(line, 3).split(" -> ")]
    advice = field(line, 4)
    row = {"name": name, "count": int(count), "refinement": refinement,
           "chance_before": chance[0], "chance_after": chance[-1],
           "parts": [part(field(line, 5))]}
    if m := re.match(r"yes: (?:(\d+)x|(\d+) of \d+) (\w+), (\d+) tr", advice):
        row.update(verdict="Refine", copies=int(m[1] or m[2]), to=m[3], traces=int(m[4]))
    elif m := re.match(r"later \(no traces left\): (\w+), (\d+) tr each", advice):
        row.update(verdict="Later", copies=0, to=m[1], traces=int(m[2]))
    elif advice.startswith("no "):
        row.update(verdict="No", copies=0, to=None, traces=0)
    else:
        raise SystemExit(f"unparsed advice {advice!r}")
    rows.append(row)
left = int(re.search(r"tr: Void Traces, (\d+) of (\d+) left", lines[-1])[1])

# relics.py reads vaulted from the catalog; relics.json follows relic-generation.json (F1's rule).
# Only the relics where the two disagree are listed.
vaulted = {r["name"]: dump["vaulted"][r["name"]] for r in table
           if r["name"] in dump["vaulted"] and dump["vaulted"][r["name"]] != r["vaulted"]}
needs = {"needed": sorted(p for p in dump["needed"] if p in rewards),
         "vaulted": vaulted, "void_traces": dump["void_traces"]}
expected = {"rows": rows, "traces_left": left}
for name, doc in (("navid-needs.json", needs), ("expected-navid.json", expected)):
    with open(os.path.join(out, name), "w") as f:
        json.dump(doc, f, indent=None, sort_keys=True, separators=(",", ":"))
        f.write("\n")
print(len(needs["needed"]), "needed paths,", len(rows), "rows,", left, "traces left")
