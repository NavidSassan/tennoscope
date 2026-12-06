"""Cut the parity fixtures for Navid's relics.py (the default chance ranking and trace plan).

Inputs (never committed): `navid_dump.json`, Navid's needed part paths and labels on the DB copy
(written by navid_dump.py, a read-only run of his tennoscope.analyze_sets), his
`relics-verbose.txt` on the same copy, and the official drop tables (`all.json` from
drops.warframestat.us; mission and bounty sections only). Output: navid-needs.json and expected-navid.json here.

    python3 -I cut_navid.py NAVID_DUMP_JSON RELICS_VERBOSE_TXT DROPS_ALL_JSON OUT_DIR

Only needed paths that some relic in relics.json drops are kept: nothing else can match a reward.
`dropped` lists the relics with a current mission or bounty drop location in the official drop
tables: the lead's vault rule (unvaulted if and only if such a location exists).
"""
import json
import os
import re
import sys

dump_path, verbose_path, drops_path, out = sys.argv[1:5]
dump = json.load(open(dump_path))
table = json.load(open(os.path.join(out, "relics.json")))
rewards = {w["path"] for r in table for w in r["rewards"]}

label_path = {label: path for path, label in dump["needed"].items()}
drops = json.load(open(drops_path))
# The lead's rule counts mission and bounty rewards only; other sections (transient, key,
# sortie rewards, the relic table itself) never unvault a relic.
MISSION_AND_BOUNTY = ("missionRewards", "cetusBountyRewards", "solarisBountyRewards",
                      "deimosRewards", "zarimanRewards", "entratiLabRewards", "hexRewards")
dropped_anywhere = set(re.findall(r'"((?:Lith|Meso|Neo|Axi|Requiem) [A-Z]*\d+) Relic',
                                  json.dumps([drops[k] for k in MISSION_AND_BOUNTY])))

lines = open(verbose_path).read().splitlines()
header = lines[0]
cols = [header.index(c) for c in ("Relic", "Owned", "Vaulted", "Chance", "Refine?", "Needed parts")]


def field(line, i):
    end = cols[i + 1] if i + 1 < len(cols) else len(line)
    return line[cols[i]:end].strip()


def part(text):
    """'Khora Prime Systems 25% (V)' -> [part path, 25.0, True]."""
    m = re.fullmatch(r"(.*) (\d+)%( \(V\))?", text)
    return [label_path[m[1]], float(m[2]), bool(m[3])]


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

needs = {"needed": sorted(p for p in dump["needed"] if p in rewards),
         "dropped": sorted(r["name"] for r in table if r["name"] in dropped_anywhere),
         "void_traces": dump["void_traces"]}
expected = {"rows": rows, "traces_left": left}
for name, doc in (("navid-needs.json", needs), ("expected-navid.json", expected)):
    with open(os.path.join(out, name), "w") as f:
        json.dump(doc, f, indent=None, sort_keys=True, separators=(",", ":"))
        f.write("\n")
print(len(needs["needed"]), "needed paths,", len(rows), "rows,", left, "traces left")
