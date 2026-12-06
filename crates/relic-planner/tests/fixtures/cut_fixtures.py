"""Cut the relic-planner parity fixtures from a run of Dominik's Python planner.

Inputs (never committed): the dump of `dump_reference.py` (needs.json, expected.json) and the
WFCD catalog JSONs it ran on. Output: relics.json, needs.json, expected-weighted.json here.

    python3 -I cut_fixtures.py DUMP_DIR CATALOG_JSON RELIC_JSON OUT_DIR

The relic table keeps only what the planner reads: relic path (the Intact projection path),
name, vaulted, reward paths with their four chances, and drop locations. Relic-generation entries
win; catalog-only relics (newer than relic-generation.json) fill the gaps, as in plan.py.
"""
import json
import os
import sys

dump, cat_path, rel_path, out = sys.argv[1:5]
REFS = ("Intact", "Exceptional", "Flawless", "Radiant")
needs = json.load(open(os.path.join(dump, "needs.json")))
expected = json.load(open(os.path.join(dump, "expected.json")))
catalog = json.load(open(cat_path))["catalog"]
relic_gen = json.load(open(rel_path))["catalog"]

cat_relic = {e["name"]: e for e in catalog if "/Projections/" in e.get("uniqueName", "")}
relics = {}
for src, entries in ((0, relic_gen), (1, cat_relic.values())):
    for e in entries:
        base, _, ref = (e.get("name") or "").rpartition(" ")
        if ref not in REFS:
            continue
        r = relics.get(base)
        if r is None:
            r = relics[base] = {"name": base, "src": src, "vaulted": bool(e.get("vaulted")),
                                "rewards": {}, "locations": []}
        elif r["src"] != src:
            continue
        if ref == "Intact":
            r["path"] = e["uniqueName"]
            r["locations"] = sorted(([l["chance"], l["location"]] for l in e.get("locations") or []),
                                    reverse=True)
        named = {rw["item"]["name"]: rw["item"]["uniqueName"]
                 for rw in (cat_relic.get(e["name"]) or {}).get("rewards") or []}
        for rw in e.get("rewards") or []:
            nm = rw["item"]["name"]
            cur = r["rewards"].setdefault(nm, {"name": nm, "path": named.get(nm),
                                              "chances": [0, 0, 0, 0]})
            cur["chances"][REFS.index(ref)] = rw.get("chance") or 0

held = needs["owned_relics"]
# held relics rank; unvaulted ones farm. Everything else never reaches either list.
keep = sorted(b for b, r in relics.items() if b in held or not r["vaulted"])
table = []
for b in keep:
    r = relics[b]
    if "path" not in r:
        continue
    table.append({"path": r["path"], "name": b, "vaulted": r["vaulted"],
                  "rewards": list(r["rewards"].values()), "locations": r["locations"][:3]})
path_of = {t["name"]: t["path"] for t in table}
reward_names = {rw["name"] for t in table for rw in t["rewards"]}

held_paths = {}
for base, refs in held.items():
    if base not in path_of:
        continue
    counts = [refs.get(ref, 0) for ref in REFS]
    held_paths[path_of[base]] = counts

fix_needs = {
    "items": [{"path": i["path"], "name": i["name"], "kind": i["category"],
               "parts_held": i["have_n"], "parts_needed": i["need_n"],
               "missing": [{"path": p["uid"], "ids": p["ids"], "need": p["need"], "have": p["have"],
                            "price": p["price"]} for p in i["missing"]]}
              for i in needs["items"]],
    "held_relics": held_paths,
    "void_traces": needs["void_traces"],
    "prices": {path: p for t in table for rw in t["rewards"]
               if (path := rw["path"]) and (p := needs["prices"].get(rw["name"])) is not None},
}


def ranked(rows, extra):
    return [{"path": path_of[r["base"]], "name": r["base"], "chance": r["p_need"],
             "score": r["score"], **{k: r[k] for k in extra}} for r in rows]


pw = {nm: w for nm, w in expected["part_weight"].items() if nm in reward_names}
table_by_name = {t["name"]: t for t in table}


def best_held(base):
    """Deliberate deviation (STATUS.md): run the held refinement that scores best. plan.py runs
    Radiant whenever one is held. Computed here with plan.py's weights, independently of Rust."""
    counts = held[base]
    scores = [sum(rw["chances"][i] / 100 * pw[rw["name"]]
                  for rw in table_by_name[base]["rewards"] if rw["name"] in pw)
              if counts.get(ref) else None for i, ref in enumerate(REFS)]
    best = max(s for s in scores if s is not None)
    return REFS[scores.index(best)], best


crack = expected["crack"]
for c in crack:
    c["use_best_held"], c["score_best_held"] = best_held(c["base"])

fix_expected = {
    "part_weight": pw,
    "crack": ranked(crack, ("use", "p_rad", "n", "use_best_held", "score_best_held")),
    "farm": ranked(expected["farm"], ("owned", "where")),
    "summary_crack": expected["summary_crack"],
    "summary_farm": expected["summary_farm"],
}
for name, doc in (("relics.json", table), ("needs.json", fix_needs),
                  ("expected-weighted.json", fix_expected)):
    with open(os.path.join(out, name), "w") as f:
        json.dump(doc, f, indent=None, sort_keys=True, separators=(",", ":"))
        f.write("\n")
print(len(table), "relics,", len(fix_needs["items"]), "items,", len(held_paths), "held relics")
