#!/usr/bin/env python3
"""Regenerate crates/progression/data/mastery-sources.json from warframe-public-export-plus.

Usage: python3 -I scripts/gen_mastery_sources.py <path to the npm package dir> [out.json]

The package (MIT, https://github.com/calamity-inc/warframe-public-export-plus) is the only
machine-readable source of per-node mastery XP: DE's own ExportRegions has no `masteryExp`.
It also carries each Warframe's Lich/Sister progenitor element (`nemesisUpgradeTag`) and the
part type that earns a modular item's mastery (`partType`). Only those three facts are kept.

Fetch the pinned version (warframe_domain's PEPLUS_VERSION, shared with F14's runtime fetch)
into an empty directory with:
  curl -sSL https://registry.npmjs.org/warframe-public-export-plus/-/warframe-public-export-plus-0.6.13.tgz | tar xz
then pass ./package.
"""

import json
import os
import sys

# Junctions are not regions in the export, but their first win pays 1,000 mastery (once on the
# normal chart, once on the Steel Path). Tags as the inventory's `Missions[].Tag` carries them.
JUNCTIONS = [
    ("VenusToMercuryJunction", "Mercury Junction", "Venus"),
    ("EarthToVenusJunction", "Venus Junction", "Earth"),
    ("EarthToMarsJunction", "Mars Junction", "Earth"),
    ("MarsToPhobosJunction", "Phobos Junction", "Mars"),
    ("MarsToCeresJunction", "Ceres Junction", "Mars"),
    ("CeresToJupiterJunction", "Jupiter Junction", "Ceres"),
    ("JupiterToEuropaJunction", "Europa Junction", "Jupiter"),
    ("JupiterToSaturnJunction", "Saturn Junction", "Jupiter"),
    ("SaturnToUranusJunction", "Uranus Junction", "Saturn"),
    ("UranusToNeptuneJunction", "Neptune Junction", "Uranus"),
    ("NeptuneToPlutoJunction", "Pluto Junction", "Neptune"),
    ("PlutoToSednaJunction", "Sedna Junction", "Pluto"),
    ("PlutoToErisJunction", "Eris Junction", "Pluto"),
]
JUNCTION_XP = 1000

# The parts whose XPInfo row carries a modular item's mastery (OpenWF SpaceNinjaServer
# src/helpers/modularWeaponHelper.ts, `xpEarningParts`).
MODULAR_KINDS = {
    "LWPT_BLADE": "zaw",
    "LWPT_GUN_BARREL": "kitgun",
    "LWPT_AMP_OCULUS": "amp",
    "LWPT_MOA_HEAD": "moa",
    "LWPT_ZANUKA_HEAD": "hound",
    "LWPT_HB_DECK": "k_drive",
}


def main(pkg, out):
    def load(name):
        with open(os.path.join(pkg, name), encoding="utf-8") as f:
            return json.load(f)

    words = load("dict.en.json")
    regions = load("ExportRegions.json")
    frames = load("ExportWarframes.json")
    weapons = load("ExportWeapons.json")
    with open(os.path.join(pkg, "package.json"), encoding="utf-8") as f:
        version = json.load(f)["version"]

    nodes = []
    for tag, node in regions.items():
        xp = node.get("masteryExp") or 0
        if xp <= 0:
            continue  # pays no mastery: not a mastery source
        nodes.append({
            "tag": tag,
            "name": words.get(node["name"], node["name"]),
            "system": words.get(node["systemName"], node["systemName"]),
            "xp": xp,
        })
    for tag, name, system in JUNCTIONS:
        nodes.append({"tag": tag, "name": name, "system": system, "xp": JUNCTION_XP})
    nodes.sort(key=lambda n: (n["system"], n["name"], n["tag"]))

    progenitors = {path: frame["nemesisUpgradeTag"]
                   for path, frame in sorted(frames.items()) if frame.get("nemesisUpgradeTag")}

    modular = []
    for path, weapon in sorted(weapons.items()):
        kind = MODULAR_KINDS.get(weapon.get("partType"))
        if kind is None:
            continue
        segments = path.split("/")
        if len(segments) > 7 and segments[7].startswith("PvPVariant"):
            continue  # Conclave copies share the part type but earn nothing
        modular.append({"path": path, "name": words.get(weapon["name"], weapon["name"]),
                        "kind": kind})

    # Incarnon Genesis → the base weapon whose path EvolutionProgress keys on, and the variants
    # that take the same adapter: weapons whose `parentName` is that base (OpenWF
    # equipmentFeaturesController.ts searches the item, then its parentName). Nothing in the
    # export links an adapter to its weapon by path, so the adapter's English name resolves the
    # base once, here, by exact name; it must name exactly one non-Conclave weapon.
    resources = load("ExportResources.json")
    weapon_by_name = {}
    for path, weapon in weapons.items():
        if "/PvPVariant" in path or weapon.get("partType"):
            continue
        weapon_by_name.setdefault(words.get(weapon["name"], weapon["name"]), []).append(path)
    incarnon = []
    for path, item in sorted(resources.items()):
        if "/IncarnonAdapters/" not in path or "/UnlockerBlueprints/" in path:
            continue
        name = words.get(item["name"], item["name"])
        if not name.endswith(" Incarnon Genesis"):
            continue
        bases = weapon_by_name.get(name[: -len(" Incarnon Genesis")], [])
        if len(bases) != 1:
            sys.exit(f"{name}: expected one base weapon, found {bases}")
        base = bases[0]
        variants = sorted(p for p, w in weapons.items()
                          if w.get("parentName") == base and "/PvPVariant" not in p)
        incarnon.append({"genesis": path, "base": base, "variants": variants})

    doc = {
        "source": f"warframe-public-export-plus {version} (MIT)",
        "nodes": nodes,
        "progenitors": progenitors,
        "modular": modular,
        "incarnon": incarnon,
    }
    with open(out, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=1, ensure_ascii=False, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    here = os.path.dirname(os.path.abspath(__file__))
    default = os.path.join(here, "..", "crates", "progression", "data", "mastery-sources.json")
    main(sys.argv[1], sys.argv[2] if len(sys.argv) == 3 else default)
