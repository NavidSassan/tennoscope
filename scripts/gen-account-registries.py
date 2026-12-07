#!/usr/bin/env python3
"""Print the game-content registries the account decoder embeds.

The account read keeps only syndicate tags, star chart regions, riven stat tags and progenitor
elements the game defines, so a string that is not game content never leaves the inventory
response. The lists come from warframe-public-export-plus (MIT), pinned:

    npm pack warframe-public-export-plus@0.6.13
    sha256 e9dbe8d994ccc72df2541c3dfa721f859088e62badde98becd2d7ddc3260a319

Usage: gen-account-registries.py <unpacked package dir>

Paste the output over `SYNDICATES` in crates/warframe-domain/src/account.rs, over `JUNCTIONS`
and `NAMED_REGIONS` in crates/warframe-acquisition/src/account.rs and over `RIVEN_STATS` in
crates/warframe-acquisition/src/riven.rs and `PROGENITOR_ELEMENTS` in
crates/warframe-acquisition/src/progression.rs, then bump the version above.
Numbered nodes (SolNode<n> and its siblings) are matched by family in the decoder, not listed.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

# `dailyLimitBin` names a bin; the inventory names the same bin by its own key.
BIN_KEYS = {
    "NORMAL": "DailyAffiliation",
    "PVP": "DailyAffiliationPvp",
    "LIBRARY": "DailyAffiliationLibrary",
    "CETUS": "DailyAffiliationCetus",
    "QUILLS": "DailyAffiliationQuills",
    "SOLARIS": "DailyAffiliationSolaris",
    "VENTKIDS": "DailyAffiliationVentkids",
    "VOX": "DailyAffiliationVox",
    "ENTRATI": "DailyAffiliationEntrati",
    "NECRALOID": "DailyAffiliationNecraloid",
    "ZARIMAN": "DailyAffiliationZariman",
    "KAHL": "DailyAffiliationKahl",
    "CAVIA": "DailyAffiliationCavia",
    "HEX": "DailyAffiliationHex",
}
NUMBERED = re.compile(r"^(SolNode|ClanNode|SettlementNode|CrewBattleNode|EventNode|PvpNode)[0-9]+$")


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    package = Path(sys.argv[1])
    syndicates = json.loads((package / "ExportSyndicates.json").read_text())
    regions = json.loads((package / "ExportRegions.json").read_text())
    upgrades = json.loads((package / "ExportUpgrades.json").read_text())

    print("const SYNDICATES: &[(&str, Option<&str>)] = &[")
    for tag in sorted(syndicates):
        limit = syndicates[tag].get("dailyLimitBin", "STANDING_LIMIT_BIN_NONE")
        limit = limit.removeprefix("STANDING_LIMIT_BIN_")
        key = "None" if limit == "NONE" else f'Some("{BIN_KEYS[limit]}")'
        print(f'    ("{tag}", {key}),')
    print("];")

    junctions = sorted(tag for tag in regions if tag.endswith("Junction"))
    named = sorted(tag for tag in regions if not NUMBERED.match(tag) and tag not in junctions)
    for name, tags in (("JUNCTIONS", junctions), ("NAMED_REGIONS", named)):
        print(f"const {name}: &[&str] = &[")
        for tag in tags:
            print(f'    "{tag}",')
        print("];")
    riven_stats = sorted(
        {
            entry["tag"]
            for path, upgrade in upgrades.items()
            if "/Upgrades/Mods/Randomized/" in path
            for entry in upgrade.get("upgradeEntries") or []
        }
    )
    print("const RIVEN_STATS: &[&str] = &[")
    for tag in riven_stats:
        print(f'    "{tag}",')
    print("];")
    innate = upgrades["/Lotus/Weapons/Grineer/KuvaLich/Upgrades/InnateDamageRandomMod"]
    print("const PROGENITOR_ELEMENTS: &[&str] = &[")
    for tag in sorted(entry["tag"] for entry in innate["upgradeEntries"]):
        print(f'    "{tag}",')
    print("];")
    print(
        f"// {len(regions)} regions: {len(regions) - len(junctions) - len(named)} numbered, "
        f"{len(junctions)} junctions, {len(named)} named",
        file=sys.stderr,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
