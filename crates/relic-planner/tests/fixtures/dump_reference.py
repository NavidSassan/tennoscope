"""Dump F5 parity data from Dominik's planner (run from a copy, never the reference itself).

Usage: HOME=<fake home> python3 -I dump_f5.py <pyrun dir> <out dir>
Writes needs.json (the planner's inputs to relic scoring) and expected.json (full crack and farm
rankings plus need_relics), recomputed with plan.py's own helpers and checked against the
summary.json it writes.
"""
import collections
import json
import os
import sys

run, out = sys.argv[1], sys.argv[2]
sys.path.insert(0, run)
import plan  # noqa: E402
import wfdata  # noqa: E402

res = plan.main(["--no-open", "--out", out, "--wiki-budget", "0"])
summary = res["summary"]
catalog = wfdata.load_catalog()
inv = wfdata.load_inventory(None)
price = json.load(open(f"{wfdata.TS}/collection-prices.json"))["prices"]
relics_by_uid = wfdata.load_relics()
relic_cat = list(relics_by_uid.values())
cat_only = {i["uniqueName"]: i for i in catalog.items if "/Projections/" in i.get("uniqueName", "")
            and i["uniqueName"] not in relics_by_uid and i.get("name")}
relic_info, relic_locations, drops_from = plan.relic_tables(relic_cat, cat_only.values())

to_get = [r for r in res["rows"] if not r["mastered"] and not r["owned"]]
part_weight, part_for = {}, {}
for r in to_get:
    for p in r["missing"]:
        w = max(p["price"] or 10, 5)
        if r["have_n"]:
            w *= 1.5
        if len(r["missing"]) == 1:
            w *= 2
        if w > part_weight.get(p["name"], 0):
            part_weight[p["name"]] = w
            part_for[p["name"]] = r

owned = collections.Counter()
refs = collections.defaultdict(collections.Counter)
for r in inv.rows:
    if r["category"] == "relic" and r["quantity"] > 0:
        d = wfdata.decode_relic_path(r["item_id"], relics_by_uid, catalog)
        if d and d["base"] and d["refinement"]:
            base, ref = d["base"], d["refinement"]
        else:
            base, _, ref = r["name"].rpartition(" ")
        owned[base] += r["quantity"]
        refs[base][ref] += r["quantity"]
traces = inv.qty_by_id.get(plan.VOID_TRACES, 0)


def score(info, i):
    wanted = [(nm, v) for nm, v in info["rewards"].items() if nm in part_weight]
    p = sum(v[i] for _, v in wanted) / 100
    s = sum(v[i] / 100 * part_weight[nm] for nm, v in wanted)
    ev = sum(v[i] / 100 * (price.get(nm) or 0) for nm, v in info["rewards"].items())
    return wanted, p, s, ev


crack = []
for base, n in owned.items():
    info = relic_info.get(base)
    if not info:
        continue
    use = 2 if refs[base].get("Radiant") else 1
    wanted, p, s, ev = score(info, use)
    if not wanted:
        continue
    _, p_rad, _, _ = score(info, 2)
    crack.append({"base": base, "n": n, "use": "Radiant" if use == 2 else "Intact", "p_need": p,
                  "score": s, "ev": ev, "p_rad": p_rad, "vaulted": info["vaulted"],
                  "refine_tip": use == 1 and p_rad - p >= 0.12,
                  "wanted": sorted(nm for nm, _ in wanted)})
crack.sort(key=lambda r: -r["score"])
farm = []
for base, info in relic_info.items():
    if info["vaulted"]:
        continue
    wanted, p, s, ev = score(info, 1)
    if not wanted:
        continue
    locs = relic_locations.get(base, [])
    farm.append({"base": base, "p_need": p, "score": s, "ev": ev, "owned": owned.get(base, 0),
                 "where": locs[0][1] if locs else "", "wanted": sorted(nm for nm, _ in wanted)})
farm.sort(key=lambda r: -r["score"])

# self-check against what plan.py itself wrote
got = [(c["base"], round(c["p_need"] * 100), round(c["score"], 1)) for c in crack]
want = [(r["base"], r["p"], r["score"]) for r in summary["relics"] if r["score"]]
assert got == want, (got[:5], want[:5])
assert farm[0]["base"] == summary["farm"][0]["relic"]

needs = []
for r in to_get:
    needs.append({
        "path": r["item"]["uniqueName"], "name": r["name"], "category": r["item"].get("category"),
        "have_n": r["have_n"], "need_n": r["need_n"],
        "missing": [{"uid": p["uid"], "ids": p["ids"], "name": p["name"], "need": p["need"],
                     "have": p["have"], "price": p["price"]} for p in r["missing"]],
    })
ref_by_base = {b: dict(c) for b, c in refs.items()}
json.dump({"items": needs, "owned_relics": ref_by_base, "void_traces": traces,
           "prices": price}, open(os.path.join(out, "needs.json"), "w"), indent=1, sort_keys=True)
json.dump({"part_weight": part_weight, "crack": crack, "farm": farm,
           "need_relics": summary["need_relics"],
           "summary_crack": summary["crack"], "summary_farm": summary["farm"]},
          open(os.path.join(out, "expected.json"), "w"), indent=1, sort_keys=True)
print(len(needs), "items;", len(part_weight), "weighted parts;", len(crack), "crack;", len(farm), "farm")
ties = [(a["base"], b["base"]) for a, b in zip(crack, crack[1:]) if a["score"] == b["score"]]
fties = [(a["base"], b["base"]) for a, b in zip(farm, farm[1:]) if a["score"] == b["score"]]
print("crack ties", ties)
print("farm ties", len(fties), fties[:10])
