"""Cut tests/fixtures/relic-values.json from the eyes bundle and Dominik's plan.py.

Usage: python3 -I cut_fixture.py <python-reference planner dir> <eyes dir> <out.json>

For a fixed sample of relics it records, per relic, the rewards (with the part path resolved from
the catalog by name), the plat price and ducats per part path, and plan.py's expected plat per run
(`ev` in relic_score, plan.py:720) at Intact and Radiant, computed with plan.py's own
relic_tables. The Rust test recomputes the plat from the paths and must match.
"""

import json
import sys


def main(planner_dir, eyes_dir, out_path):
    sys.path.insert(0, planner_dir)
    import plan  # noqa: E402  (read-only use of the reference)

    relic_entries = json.load(open(f"{eyes_dir}/relic-generation.json"))["catalog"]
    catalog = json.load(open(f"{eyes_dir}/catalog-generation.json"))["catalog"]
    price = json.load(open(f"{eyes_dir}/collection-prices.json"))["prices"]

    # Reward name -> (part path, ducats), from each item's components.
    part = {}
    for item in catalog:
        for comp in item.get("components") or []:
            if comp["name"] == "Blueprint":
                name = f"{item['name']} Blueprint"
            else:
                name = f"{item['name']} {comp['name']}"
            part.setdefault(name, (comp["uniqueName"], comp.get("ducats")))
            part.setdefault(f"{name} Blueprint", (comp["uniqueName"], comp.get("ducats")))

    relic_info, _, _ = plan.relic_tables(relic_entries)
    intact_path = {}
    for r in relic_entries:
        base, _, ref = r["name"].rpartition(" ")
        if ref == "Intact":
            intact_path[base] = r["uniqueName"]

    bases = sorted(b for b in relic_info if b in intact_path)
    sample = sorted(set(bases[::25]) | {"Axi C5", "Meso G5", "Neo N2"})
    relics, prices, ducats = [], {}, {}
    for base in sample:
        info = relic_info[base]
        rewards = []
        for name, (_rarity, intact, radiant) in sorted(info["rewards"].items()):
            path, duc = part.get(name, (None, None))
            if path and price.get(name):
                prices[path] = price[name]
            if path and duc:
                ducats[path] = duc
            rewards.append({"name": name, "path": path, "intact": intact, "radiant": radiant})
        ev = [sum(v[i] / 100 * (price.get(nm) or 0) for nm, v in info["rewards"].items())
              for i in (1, 2)]
        relics.append({"path": intact_path[base], "name": base, "vaulted": info["vaulted"],
                       "rewards": rewards, "ev_intact": ev[0], "ev_radiant": ev[1]})
    with open(out_path, "w") as f:
        json.dump({"relics": relics, "prices": prices, "ducats": ducats}, f, indent=1, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
