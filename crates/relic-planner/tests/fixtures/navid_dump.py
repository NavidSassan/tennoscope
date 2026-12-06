"""Dump Navid's relics.py inputs: needed part keys and per-relic catalog vaulted flags.
Usage: python3 -I navid_dump.py RUN_DIR DB CATALOG OUT_JSON"""
import json, sys
run, db, cat, out = sys.argv[1:5]
sys.path.insert(0, run)
import tennoscope as ts
inv = ts.load_inventory(db); catalog = ts.load_catalog(cat)
needed = {}
for s in ts.analyze_sets(catalog, inv, ts.DEFAULT_CATEGORIES, frozenset()):
    if s.state is None:
        for p in s.missing:
            if p.is_recipe:
                needed[ts.part_key(p.uid)] = f'{s.name} {p.name}'  # relics.py's label
vaulted = {}
for i in catalog:
    if i.get('category') == 'Relics':
        base, _, ref = i['name'].rpartition(' ')
        if ref == 'Intact':
            vaulted[base] = bool(i.get('vaulted'))
json.dump({"needed": needed, "vaulted": vaulted,
           "void_traces": inv.by_name.get('Void Traces', 0)}, open(out, 'w'), indent=0, sort_keys=True)
print(len(needed), 'needed')
