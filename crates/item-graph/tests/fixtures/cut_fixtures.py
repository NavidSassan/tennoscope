#!/usr/bin/env python3
"""Cut the item-graph parity fixtures from the real exports, with the Python planner's answers.

    python3 -I cut_fixtures.py PLANNER_DIR CATALOG RELICS EXPORT_RECIPES DROP_TABLES SUMMARY OUT_DIR [--full]

PLANNER_DIR is Dominik's `planner/` (the behaviour reference, read-only). CATALOG and RELICS are
TennoScope's cached `catalog-generation.json` and `relic-generation.json`, EXPORT_RECIPES is DE's
`ExportRecipes_en.json`, DROP_TABLES is `drops.warframestat.us/data/all.json`, and SUMMARY is the
planner's `summary.json` from a real run (its `relics[].rewards` rows are the planner's displayed
relic rewards). Without --full it writes a small cut (fixture-*.json), the planner's answers on it
(expected.json) and the displayed rewards of the cut's relics the summary covers
(expected-displayed.json), for the committed tests. Only those reward rows leave the summary: no
counts, account data or other fields. With --full it writes the planner's answers on the whole
exports (expected-full.json) for the #[ignore]d full-data test, which reads the exports and the
summary themselves from the same directory; nothing from a --full run is committed.

The cut keeps game facts only. Prose fields (descriptions, patch logs) and every field WFCD scrapes
from the wiki's pages (wikiaUrl, wikiaThumbnail, introduced, release and vault dates) are dropped,
because wiki text is CC BY-NC-SA and must never be committed.
"""
import collections
import json
import os
import re
import sys

DROP_FIELDS = {"patchlogs", "attacks", "description", "wikiaUrl", "wikiaThumbnail", "wikiAvailable",
               "introduced", "releaseDate", "vaultDate", "estimatedVaultDate", "levelStats", "parents",
               "parentUniqueNames",
               "marketInfo", "abilities"}

ITEMS = ["Akvasto Prime", "Vasto Prime", "Akbronco Prime", "Bronco Prime", "Garuda", "Garuda Prime",
         "Grimoire", "Stropha", "Detron", "Sheev", "Akmagnus Prime", "Magnus Prime",
         "Kavasa Prime Kubrow Collar", "Dual Decurion", "Broken War", "Orokin Cell",
         "Excalibur Prime", "Para Moa", "Bad Baby", "Kuva Lancer", "Gara", "Ruhang",
         "Vaykor Marelok", "Kuva Bramma"]
# Axi S20, Lith K12 and Lith Q3 are three of the 15 relics whose vaulted flag differs between
# the two WFCD files (the drop tables decide them: vaulted); Axi C13 is in the item catalog only,
# flagged vaulted, yet still drops from missions.
RELIC_BASES = ["Axi A1", "Axi A5", "Axi S20", "Neo Y2", "Lith C15", "Vanguard C1", "Axi K3",
               "Requiem Eterna", "Lith K12", "Lith Q3", "Axi C13"]
DECODE = [
    "/Lotus/Types/Game/Projections/T4VoidProjectionLimboPrimeAPlatinum",
    "/Lotus/StoreItems/Types/Game/Projections/T3VoidProjectionCitrinePrimeEBronze",
    "Sys [Info]: ResourceLoader (/Lotus/Types/Game/Projections/T4VoidProjectionLimboPrimeAPlatinum) Found 19",
    "/Lotus/Types/Game/Projections/T5VoidProjectionImmortalOmniA",
    "/Lotus/Types/Game/Projections/T4VanguardVaultABronze",
    "/Lotus/Types/Game/Projections/T2VoidProjectionFooBSilver",
    "/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint",
    "",
]


def strip(d):
    out = {k: v for k, v in d.items() if k not in DROP_FIELDS}
    if "components" in out:
        out["components"] = [strip(c) for c in out["components"]]
    return out


def parts_json(p):
    return {"label": p["label"], "short": p["short"], "uid": p["uid"], "need": p["need"],
            "ids": p["ids"], "sub": p["sub"], "sub_res": [list(x) for x in p["sub_res"]],
            "subparts": [parts_json(s) for s in p["subparts"]]}


def answers(plan, wfdata, catalog_items, relic_entries, recipes, masterable_scope=None):
    cat = wfdata.Catalog(catalog_items)
    relics_by_uid = {r["uniqueName"]: r for r in relic_entries}
    by_result = collections.defaultdict(list)
    for r in recipes:
        by_result[r["resultType"]].append(r["uniqueName"])
    masterables = wfdata.masterable_items(cat)
    items = plan.dedup_items(masterables, set())
    masterable_names = {it["name"] for it, _ in items}
    masterable_by_uid = {u: it for it, uids in items for u in uids}
    m = plan.PartMatcher({}, {}, masterable_by_uid=masterable_by_uid,
                         masterable_names=masterable_names, by_result=by_result)
    out = {"masterable_groups": [[it["uniqueName"], uids] for it, uids in items], "items": {}}
    for it, _ in items:
        if masterable_scope is not None and it["name"] not in masterable_scope:
            continue
        comps, res = m.merge_components(it)
        parts, all_res = m.item_parts(it)
        out["items"][it["uniqueName"]] = {
            "slots": [[u, c["need"]] for u, c in comps.items()],
            "resources": [list(x) for x in res],
            "part_ids": {c["comp"]["uniqueName"]: plan.part_ids(c["comp"], by_result)
                         for c in comps.values()},
            "parts": [parts_json(p) for p in parts],
            "all_resources": [list(x) for x in all_res],
        }
    cat_only = [i for i in catalog_items if "/Projections/" in i.get("uniqueName", "")
                and i["uniqueName"] not in relics_by_uid and i.get("name")]
    info, locs, drops = plan.relic_tables(relic_entries, cat_only)
    out["relic_info"] = info
    out["relic_locations"] = {b: [list(x) for x in v] for b, v in locs.items()}
    out["drops_from"] = dict(drops)
    out["decode"] = []
    for p in DECODE + [r["uniqueName"] for r in relic_entries] + [i["uniqueName"] for i in cat_only]:
        d = wfdata.decode_relic_path(p, relics_by_uid, cat)
        if d is not None:
            d = {k: v for k, v in d.items() if k != "entry"}
        out["decode"].append([p, d])
    names = {}
    for it in catalog_items:
        for c in it.get("components") or []:
            names[c["uniqueName"]] = cat.name_of(c["uniqueName"])
        names[it["uniqueName"]] = cat.name_of(it["uniqueName"])
    out["name_of"] = names
    return out


def cut_drop_tables(drops, items):
    """The drop-table records that name an item, part or relic of the cut, keeping the file's
    shape. Relics are kept as the tables name them: "Axi A1 Relic", "Axi A1 Relic (Radiant)"."""
    names = set()
    for it in items:
        names.add(it["name"])
        for c in it.get("components") or []:
            n = c["name"] if c["name"].startswith(it["name"]) else f"{it['name']} {c['name']}"
            names.update({n, n + " Blueprint"})

    for it in items:
        if "/Projections/" in it["uniqueName"]:
            base = it["name"].rpartition(" ")[0] if it["name"].rpartition(" ")[2] in (
                "Intact", "Exceptional", "Flawless", "Radiant") else it["name"][:-len(" Relic")]
            names.update({base + " Relic", base + " Relic (Radiant)"})

    def keep(name):
        head, _, rest = name.partition(" ")
        return name in names or (head.endswith("X") and rest in names)

    def cut_rewards(rewards):
        if isinstance(rewards, dict):
            return {rot: [r for r in rs if keep(r["itemName"])] for rot, rs in rewards.items()}
        return [r for r in rewards if keep(r["itemName"])]

    def kept(rewards):
        return any(rewards.values()) if isinstance(rewards, dict) else bool(rewards)

    out = {"missionRewards": {}}
    for planet, nodes in drops["missionRewards"].items():
        for node, mission in nodes.items():
            rewards = cut_rewards(mission["rewards"])
            if kept(rewards):
                out["missionRewards"].setdefault(planet, {})[node] = {
                    "gameMode": mission["gameMode"], "rewards": rewards}
    out["keyRewards"] = [{"keyName": k["keyName"], "rewards": cut_rewards(k["rewards"])}
                         for k in drops["keyRewards"] if kept(cut_rewards(k["rewards"]))]
    out["transientRewards"] = [{"objectiveName": t["objectiveName"], "rewards": cut_rewards(t["rewards"])}
                               for t in drops["transientRewards"] if kept(cut_rewards(t["rewards"]))]
    for key in ("cetusBountyRewards", "solarisBountyRewards", "deimosRewards", "zarimanRewards",
                "entratiLabRewards", "hexRewards"):
        tables = []
        for b in drops[key]:
            rewards = {rot: [r for r in rs if keep(r["itemName"])] for rot, rs in b["rewards"].items()}
            if any(rewards.values()):
                tables.append({"bountyLevel": b["bountyLevel"], "rewards": rewards})
        out[key] = tables
    out["syndicates"] = {k: [o for o in v if keep(o["item"])] for k, v in drops["syndicates"].items()}
    out["syndicates"] = {k: v for k, v in out["syndicates"].items() if v}
    return out


def main(argv):
    full = "--full" in argv
    planner, catalog_path, relics_path, recipes_path, drops_path, summary_path, out_dir = [
        a for a in argv if a != "--full"]
    sys.path.insert(0, planner)
    import plan  # noqa: E402
    import wfdata  # noqa: E402
    catalog_doc = json.load(open(catalog_path, encoding="utf-8"))
    relics_doc = json.load(open(relics_path, encoding="utf-8"))
    catalog, relics = catalog_doc["catalog"], relics_doc["catalog"]
    recipes = json.load(open(recipes_path, encoding="utf-8"))["ExportRecipes"]
    if full:
        doc = answers(plan, wfdata, catalog, relics, recipes)
        with open(os.path.join(out_dir, "expected-full.json"), "w", encoding="utf-8") as f:
            json.dump(doc, f, sort_keys=True)
        # plan.py's resource "where" (its res_cat/Location lines), by path.
        locations = {}
        for i in catalog:
            if i.get("category") in ("Misc", "Resources"):
                m = re.search(r"Location:\s*(.+)", i.get("description") or "")
                if m and m.group(1).strip():
                    locations[i["uniqueName"]] = m.group(1).strip()
        with open(os.path.join(out_dir, "expected-locations.json"), "w", encoding="utf-8") as f:
            json.dump(locations, f, sort_keys=True)
        return
    by_name = collections.defaultdict(list)
    for i in catalog:
        by_name[i["name"]].append(i)
    keep = []
    for n in ITEMS:
        assert by_name.get(n), n
        keep += by_name[n]
    keep += [i for i in catalog if "/Projections/" in i["uniqueName"]
             and i["name"].rpartition(" ")[0] in RELIC_BASES]
    keep = [strip(i) for i in keep]
    keep_relics = [strip(r) for r in relics if r["name"].rpartition(" ")[0] in RELIC_BASES]
    paths = {i["uniqueName"] for i in keep} | {c["uniqueName"] for i in keep for c in i.get("components") or []}
    keep_recipes = [r for r in recipes if r["resultType"] in paths]
    doc = answers(plan, wfdata, keep, keep_relics, keep_recipes, masterable_scope=set(ITEMS))
    drops = json.load(open(drops_path, encoding="utf-8"))
    summary = json.load(open(summary_path, encoding="utf-8"))
    displayed = {r["base"]: r["rewards"] for r in summary["relics"]
                 if r["base"].rpartition(" ")[0] in RELIC_BASES or r["base"] in RELIC_BASES}
    # fetched_unix stays: without the drop tables, the newer file's vaulted flag decides.
    for name, body in (("fixture-catalog.json",
                        {"catalog": keep, "fetched_unix": catalog_doc["fetched_unix"]}),
                       ("fixture-relics.json",
                        {"catalog": keep_relics, "fetched_unix": relics_doc["fetched_unix"]}),
                       ("fixture-recipes.json", {"ExportRecipes": keep_recipes}),
                       ("fixture-drop-tables.json", cut_drop_tables(drops, keep)),
                       ("expected.json", doc),
                       ("expected-displayed.json", displayed)):
        with open(os.path.join(out_dir, name), "w", encoding="utf-8") as f:
            json.dump(body, f, indent=None if name.startswith("fixture") else 1, sort_keys=True,
                      ensure_ascii=False)
            f.write("\n")


if __name__ == "__main__":
    main(sys.argv[1:])
